class_name TorkVramRd
extends RefCounted
## BufferedVRAM RenderingDevice consumer — the executor half of
## `modules/tork_vram` (CPU staging / dirty-range planning /
## fence contract there; actual GPU buffers here).
##
## Semantics mirror `tork_vram::BufferedMirror` exactly, so the
## Rust crate stays the canonical contract and this class is its
## RenderingDevice twin (the same arrangement as
## tork_instancing_rd.gd for `tork_hiz::instance`):
##
## - CPU staging buffer + double/triple-buffered slot ring; each
##   slot owns a real `storage_buffer_create` buffer and its own
##   coalesced dirty-range set. A change dirties the range in
##   *every* slot; each frame uploads only what the slot being
##   written is missing (`buffer_update` per copy), so a slot
##   skipped for several frames accumulates everything it missed.
## - Unchanged writes are byte-compared and dirty nothing.
## - Fence gating: `plan_upload` refuses with
##   `{"error": "slot_busy", ...}` when the next slot's fence has
##   not completed — a slot is never overwritten while the caller
##   still considers its frame in flight.
## - Budgeted plans cap bytes per frame, split at element
##   boundaries (never tearing an element); the remainder stays
##   dirty and is reported as `deferred_bytes`. Plans are pure
##   until `commit_plan`; `apply_plan` performs the realloc +
##   `buffer_update` copies, so a failed apply loses nothing.
## - Growth doubles capacity (next power of two); each slot's
##   next plan carries `realloc` and re-uploads the live range
##   exactly once. `swap_remove`/`truncate` keep the buffer dense
##   for indirect draw counts.
##
## Frame flow:
##   vram.write_element(i, record)        # staging, byte-compared
##   var plan := vram.upload(budget)      # plan + apply + commit
##   bind vram.current_buffer()           # slot just committed
##   vram.complete_fence(plan.fence)      # when the frame retires
##
## Fence honesty: Godot's RenderingDevice exposes no fence
## object, so completion is caller-reported, exactly like the
## Rust contract. `sync_and_complete_all()` is the exact path
## for a local RenderingDevice (tests/tools); on the main device
## `note_presented()` applies a caller-asserted bounded-latency
## model (at most `slots` frames in flight). `buffer_update`
## commands execute in submission order on the GPU, so the gate
## is conservative for plain updates; it is load-bearing for
## realloc, where the old buffer RID is freed.
##
## Honest limits: lavapipe readback in CI proves upload wiring +
## byte parity with staging, not real-GPU frame cost. Staging
## mutation is single-threaded (render thread), like the bridge.

const ERROR_SLOT_BUSY := "slot_busy"
const ERROR_BUDGET_TOO_SMALL := "budget_too_small"
const ERROR_STALE_PLAN := "stale_plan"
const ERROR_NOT_SETUP := "not_setup"

var _rd: RenderingDevice
var _stride: int = 0
var _alignment: int = 4
var _initial_capacity: int = 0
var _merge_gap: int = 64
var _buffer_id: int = 0
var _usage: int = 0 # StorageBufferUsage bits for slot buffers

var _staging := PackedByteArray()
var _len: int = 0
var _capacity: int = 0
# Per slot: {buffer: RID, allocated_capacity: int,
#   dirty: Array[Vector2i] (start, end) sorted/coalesced,
#   in_flight_fence: int (-1 = none), element_count: int}
var _slots: Array = []
var _next_slot: int = 0
var _current_slot: int = -1 # last committed slot, -1 before frame 0
var _frame: int = 0
var _completed_fence: int = 0
var _presented_frames: int = 0
var _generation: int = 0 # bumped when any slot buffer is recreated

var _stats := {
	"frames_committed": 0,
	"uploaded_bytes": 0,
	"upload_copies": 0,
	"deferred_bytes": 0,
	"reallocs": 0,
	"full_uploads": 0,
	"slot_busy_rejections": 0,
}


## Configure the mirror. `slots` is 2 (double) or 3 (triple);
## `stride` must be a multiple of `alignment` (power of two),
## matching `tork_vram::BufferLayout::validate`. `usage` is
## forwarded to `storage_buffer_create` (e.g.
## STORAGE_BUFFER_USAGE_DISPATCH_INDIRECT when the mirrored
## buffer itself feeds an indirect draw). Returns false and
## logs on invalid input; no GPU buffer is created until the
## first plan applies (realloc), like the Rust mirror.
func setup(rd: RenderingDevice, stride: int, slots: int = 3,
		initial_capacity: int = 1024, merge_gap_bytes: int = 64,
		alignment: int = 4, buffer_id: int = 0,
		usage: int = 0) -> bool:
	if rd == null or stride <= 0 or slots < 2 or slots > 3 \
			or alignment <= 0 or (alignment & (alignment - 1)) != 0 \
			or stride % alignment != 0 or initial_capacity < 0 \
			or merge_gap_bytes < 0:
		push_error("TorkVram: invalid setup stride=%d slots=%d "
				% [stride, slots]
				+ "alignment=%d capacity=%d"
				% [alignment, initial_capacity])
		return false
	shutdown()
	_rd = rd
	_stride = stride
	_alignment = alignment
	_initial_capacity = initial_capacity
	_merge_gap = merge_gap_bytes
	_buffer_id = buffer_id
	_usage = usage
	_capacity = initial_capacity
	_len = 0
	_staging.resize(_capacity * _stride)
	_slots.clear()
	for i in slots:
		_slots.append({
			"buffer": RID(),
			"allocated_capacity": 0,
			"dirty": [],
			"in_flight_fence": -1,
			"element_count": 0,
		})
	_next_slot = 0
	_current_slot = -1
	_frame = 0
	_completed_fence = 0
	_presented_frames = 0
	for key in _stats:
		_stats[key] = 0
	return true


func is_setup() -> bool:
	return _rd != null and _stride > 0


func stride() -> int:
	return _stride


func len() -> int:
	return _len


func is_empty() -> bool:
	return _len == 0


func capacity() -> int:
	return _capacity


func slot_count() -> int:
	return _slots.size()


func next_slot() -> int:
	return _next_slot


## Slot committed by the most recent upload (-1 before the
## first): the buffer to bind for this frame's draw.
func current_slot() -> int:
	return _current_slot


func frame() -> int:
	return _frame


func buffer_id() -> int:
	return _buffer_id


## Bumped whenever a slot buffer RID is recreated (realloc), so
## uniform-set caches keyed on buffer RIDs can invalidate.
func buffer_generation() -> int:
	return _generation


func stats() -> Dictionary:
	return _stats.duplicate()


## GPU buffer for a slot (invalid until its first realloc).
func slot_buffer(slot: int) -> RID:
	if slot < 0 or slot >= _slots.size():
		return RID()
	return _slots[slot]["buffer"]


## Buffer committed by the last upload, for binding this frame.
func current_buffer() -> RID:
	return slot_buffer(_current_slot)


func slot_element_count(slot: int) -> int:
	if slot < 0 or slot >= _slots.size():
		return 0
	return int(_slots[slot]["element_count"])


func dirty_bytes(slot: int) -> int:
	if slot < 0 or slot >= _slots.size():
		return 0
	var total := 0
	for r in _slots[slot]["dirty"]:
		total += (r as Vector2i).y - (r as Vector2i).x
	return total


func pending_dirty_bytes() -> int:
	return dirty_bytes(_next_slot)


func staging_bytes() -> PackedByteArray:
	return _staging.slice(0, _len * _stride)


func element_bytes(index: int) -> PackedByteArray:
	if index < 0 or index >= _len:
		return PackedByteArray()
	return _staging.slice(index * _stride, (index + 1) * _stride)


# --- staging mutation (mirrors BufferedMirror) ---

func _mark_dirty(start: int, end: int) -> void:
	if end <= start:
		return
	for slot in _slots:
		var dirty: Array = slot["dirty"]
		# Fast path: appends/merges at the tail (near-sequential
		# ECS sync order) stay O(1) amortised.
		if not dirty.is_empty():
			var last: Vector2i = dirty[dirty.size() - 1]
			if start >= last.x:
				if start <= last.y + _merge_gap:
					dirty[dirty.size() - 1] = \
							Vector2i(last.x, maxi(last.y, end))
				else:
					dirty.append(Vector2i(start, end))
				continue
		var merged := Vector2i(start, end)
		var out: Array = []
		var inserted := false
		for r in dirty:
			var range_v: Vector2i = r
			if range_v.y + _merge_gap < merged.x:
				out.append(range_v)
			elif merged.y + _merge_gap < range_v.x:
				if not inserted:
					out.append(merged)
					inserted = true
				out.append(range_v)
			else:
				merged = Vector2i(mini(merged.x, range_v.x),
						maxi(merged.y, range_v.y))
		if not inserted:
			out.append(merged)
		slot["dirty"] = out


func _mark_element_dirty(index: int) -> void:
	_mark_dirty(index * _stride, (index + 1) * _stride)


## Mark the whole live range dirty in every slot (device loss,
## buffer recreation, raw staging writes).
func mark_all_dirty() -> void:
	_mark_dirty(0, _len * _stride)


## Grow capacity to hold at least `count` elements (next power
## of two, never shrinking). Growth marks the live range dirty
## in every slot and makes each slot's next plan carry realloc.
## Returns whether it grew.
func reserve(count: int) -> bool:
	if count <= _capacity:
		return false
	var want := maxi(maxi(count, _initial_capacity), 1)
	var grown := 1
	while grown < want:
		grown *= 2
	_staging.resize(grown * _stride)
	_capacity = grown
	mark_all_dirty()
	return true


## Append one element; returns its index or -1 on bad input.
func push_element(bytes: PackedByteArray) -> int:
	if not is_setup() or bytes.size() != _stride:
		push_error("TorkVram: push_element size %d != stride %d"
				% [bytes.size(), _stride])
		return -1
	reserve(_len + 1)
	var index := _len
	for b in _stride:
		_staging[index * _stride + b] = bytes[b]
	_len += 1
	_mark_element_dirty(index)
	return index


## Write one element. Returns true when the bytes changed (and
## the range was dirtied in every slot); identical writes dirty
## nothing — the mostly-static instance data fast path.
func write_element(index: int, bytes: PackedByteArray) -> bool:
	if not is_setup() or bytes.size() != _stride \
			or index < 0 or index >= _len:
		push_error("TorkVram: write_element bad index/size "
				+ "%d/%d (len %d, stride %d)"
				% [index, bytes.size(), _len, _stride])
		return false
	var base := index * _stride
	var changed := false
	for b in _stride:
		if _staging[base + b] != bytes[b]:
			changed = true
			break
	if not changed:
		return false
	for b in _stride:
		_staging[base + b] = bytes[b]
	_mark_element_dirty(index)
	return true


## Write a run of whole elements starting at `start`. Returns
## how many elements actually changed; only changed runs dirty.
func write_range(start: int, bytes: PackedByteArray) -> int:
	if not is_setup() or bytes.size() % _stride != 0:
		push_error("TorkVram: write_range size %d not a stride "
				% bytes.size() + "multiple of %d" % _stride)
		return -1
	var count := bytes.size() / _stride
	if start < 0 or start + count > _len:
		push_error("TorkVram: write_range %d+%d past len %d"
				% [start, count, _len])
		return -1
	var changed := 0
	var run_start := -1
	for i in count:
		var idx := start + i
		var base := idx * _stride
		var differs := false
		for b in _stride:
			if _staging[base + b] != bytes[i * _stride + b]:
				differs = true
				break
		if differs:
			for b in _stride:
				_staging[base + b] = bytes[i * _stride + b]
			changed += 1
			if run_start < 0:
				run_start = idx
		elif run_start >= 0:
			_mark_dirty(run_start * _stride, idx * _stride)
			run_start = -1
	if run_start >= 0:
		_mark_dirty(run_start * _stride, (start + count) * _stride)
	return changed


## Replace the whole live range with `count` packed elements
## (the register-instances path): grows/truncates as needed and
## dirties only changed runs. Returns changed element count.
func set_elements(packed: PackedByteArray, count: int) -> int:
	if not is_setup() or count < 0 \
			or packed.size() < count * _stride:
		push_error("TorkVram: set_elements packed %d < %d elements"
				% [packed.size(), count])
		return -1
	reserve(count)
	var changed := 0
	if _len > 0:
		changed += write_range(0,
				packed.slice(0, mini(_len, count) * _stride))
	if count > _len:
		# New tail elements: copy + dirty as one range.
		for i in range(_len, count):
			for b in _stride:
				_staging[i * _stride + b] = packed[i * _stride + b]
		_mark_dirty(_len * _stride, count * _stride)
		changed += count - _len
	_len = count
	_clip_dirty()
	return changed


## Remove an element by moving the last into its place (dense
## instance-buffer semantics). Returns whether an element moved.
func swap_remove(index: int) -> bool:
	if index < 0 or index >= _len:
		push_error("TorkVram: swap_remove %d past len %d"
				% [index, _len])
		return false
	var last := _len - 1
	var moved := index != last
	if moved:
		for b in _stride:
			_staging[index * _stride + b] = \
					_staging[last * _stride + b]
	_len -= 1
	_clip_dirty()
	if moved:
		_mark_element_dirty(index)
	return moved


## Shrink the live range; capacity and GPU allocations stay,
## the plan's element_count carries the new live count.
func truncate(new_len: int) -> void:
	if new_len < _len:
		_len = maxi(new_len, 0)
		_clip_dirty()


func clear() -> void:
	truncate(0)


func _clip_dirty() -> void:
	var live_end := _len * _stride
	for slot in _slots:
		var out: Array = []
		for r in slot["dirty"]:
			var range_v: Vector2i = r
			if range_v.x < live_end:
				out.append(Vector2i(range_v.x,
						mini(range_v.y, live_end)))
		slot["dirty"] = out


# --- plan / apply / commit ---

## Compute the upload plan for the next slot. Pure: nothing is
## cleared until commit_plan. `budget` < 0 uploads everything
## pending; otherwise caps bytes, split at element boundaries.
## On refusal returns {"error": ..., ...} and queues nothing.
func plan_upload(budget: int = -1) -> Dictionary:
	if not is_setup():
		return {"error": ERROR_NOT_SETUP}
	var slot: Dictionary = _slots[_next_slot]
	var fence := int(slot["in_flight_fence"])
	if fence >= 0 and fence > _completed_fence:
		_stats["slot_busy_rejections"] += 1
		return {"error": ERROR_SLOT_BUSY, "slot": _next_slot,
				"fence": fence,
				"completed_fence": _completed_fence}
	var total_dirty := dirty_bytes(_next_slot)
	if budget >= 0 and budget < _stride and total_dirty > 0:
		return {"error": ERROR_BUDGET_TOO_SMALL,
				"budget": budget, "stride": _stride}
	var copies: Array = [] # Vector2i (dst_offset, byte_len)
	var upload_bytes := 0
	var remaining := budget if budget >= 0 else 1 << 62
	for r in slot["dirty"]:
		if remaining <= 0:
			break
		var range_v: Vector2i = r
		var take := mini(range_v.y - range_v.x, remaining)
		take = (take / _stride) * _stride
		if take <= 0:
			break
		copies.append(Vector2i(range_v.x, take))
		upload_bytes += take
		remaining -= take
	var live_bytes := _len * _stride
	return {
		"frame": _frame,
		"fence": _frame + 1,
		"slot": _next_slot,
		"buffer_id": _buffer_id,
		"element_count": _len,
		"capacity_elements": _capacity,
		"realloc": int(slot["allocated_capacity"]) != _capacity,
		"copies": copies,
		"upload_bytes": upload_bytes,
		"deferred_bytes": total_dirty - upload_bytes,
		"full_upload": live_bytes > 0 and upload_bytes >= live_bytes,
	}


## Apply a plan to the GPU: (re)allocate the slot buffer when
## the plan carries realloc, then one `buffer_update` per copy.
## Does not commit; on failure dirty ranges remain for retry.
func apply_plan(plan: Dictionary) -> bool:
	if not is_setup() or plan.has("error") \
			or int(plan.get("frame", -1)) != _frame \
			or int(plan.get("slot", -1)) != _next_slot:
		push_error("TorkVram: apply_plan stale/invalid plan")
		return false
	var slot: Dictionary = _slots[_next_slot]
	if bool(plan["realloc"]):
		TorkRdCommon.free_rid(_rd, slot["buffer"])
		var bytes := int(plan["capacity_elements"]) * _stride
		# A zero-capacity mirror still needs a bindable buffer;
		# allocate one element and report capacity honestly.
		slot["buffer"] = _rd.storage_buffer_create(
				maxi(bytes, _stride), PackedByteArray(), _usage)
		_generation += 1
		if not (slot["buffer"] as RID).is_valid():
			push_error("TorkVram: slot buffer create failed "
					+ "(%d bytes)" % bytes)
			return false
	elif not (slot["buffer"] as RID).is_valid():
		push_error("TorkVram: apply_plan before first realloc")
		return false
	for c in plan["copies"]:
		var copy: Vector2i = c
		_rd.buffer_update(slot["buffer"], copy.x, copy.y,
				_staging.slice(copy.x, copy.x + copy.y))
	return true


## Commit a plan after its copies were handed to the GPU:
## clear exactly the uploaded ranges for that slot, stamp its
## fence, rotate. Stale plans are refused.
func commit_plan(plan: Dictionary) -> bool:
	if plan.has("error") \
			or int(plan.get("frame", -1)) != _frame \
			or int(plan.get("slot", -1)) != _next_slot:
		return false
	var slot: Dictionary = _slots[_next_slot]
	# Subtract uploaded ranges (sorted copies, sorted dirty).
	var out: Array = []
	var copies: Array = plan["copies"]
	var cut_idx := 0
	for r in slot["dirty"]:
		var range_v: Vector2i = r
		var start := range_v.x
		while cut_idx < copies.size() \
				and (copies[cut_idx] as Vector2i).x \
						+ (copies[cut_idx] as Vector2i).y <= start:
			cut_idx += 1
		var i := cut_idx
		while i < copies.size() \
				and (copies[i] as Vector2i).x < range_v.y:
			var cut: Vector2i = copies[i]
			if cut.x > start:
				out.append(Vector2i(start, mini(cut.x, range_v.y)))
			start = maxi(start, cut.x + cut.y)
			if start >= range_v.y:
				break
			i += 1
		if start < range_v.y:
			out.append(Vector2i(start, range_v.y))
	slot["dirty"] = out
	slot["allocated_capacity"] = int(plan["capacity_elements"])
	slot["in_flight_fence"] = int(plan["fence"])
	slot["element_count"] = int(plan["element_count"])
	_stats["frames_committed"] += 1
	_stats["uploaded_bytes"] += int(plan["upload_bytes"])
	_stats["upload_copies"] += copies.size()
	_stats["deferred_bytes"] += int(plan["deferred_bytes"])
	if bool(plan["realloc"]):
		_stats["reallocs"] += 1
	if bool(plan["full_upload"]):
		_stats["full_uploads"] += 1
	_current_slot = _next_slot
	_next_slot = (_next_slot + 1) % _slots.size()
	_frame += 1
	return true


## Per-frame entry point: plan + apply + commit. Returns the
## committed plan, or the refusal dictionary (slot_busy /
## budget_too_small) with nothing queued.
func upload(budget: int = -1) -> Dictionary:
	var plan := plan_upload(budget)
	if plan.has("error"):
		return plan
	if not apply_plan(plan):
		return {"error": "apply_failed", "slot": _next_slot}
	if not commit_plan(plan):
		return {"error": ERROR_STALE_PLAN}
	return plan


# --- fences ---

## Record that GPU work up to `fence` completed, freeing slots
## stamped at or below it for reuse.
func complete_fence(fence: int) -> void:
	_completed_fence = maxi(_completed_fence, fence)
	for slot in _slots:
		if int(slot["in_flight_fence"]) >= 0 \
				and int(slot["in_flight_fence"]) <= _completed_fence:
			slot["in_flight_fence"] = -1


func complete_all() -> void:
	complete_fence(1 << 62)


func completed_fence() -> int:
	return _completed_fence


func slot_in_flight(slot: int) -> bool:
	if slot < 0 or slot >= _slots.size():
		return false
	return int(_slots[slot]["in_flight_fence"]) >= 0


## Exact completion for a local RenderingDevice: submit + sync
## drains the queue, then every fence is complete. Main-device
## callers must not use this (sync is local-only); they report
## completion via complete_fence / note_presented instead.
func sync_and_complete_all() -> void:
	if _rd == null:
		return
	_rd.submit()
	_rd.sync()
	complete_all()


## Bounded-latency completion for the main device: call once
## per presented frame; fences older than the slot ring are
## completed. This asserts at most `slots` frames are in flight
## — the standard ring-buffer assumption, stated, not measured.
func note_presented() -> void:
	_presented_frames += 1
	complete_fence(_presented_frames - _slots.size())


# --- readback / verification (tests, debug; stalls) ---

## Synchronous readback of a slot's live range.
func readback_slot(slot: int) -> PackedByteArray:
	var buffer := slot_buffer(slot)
	if buffer.is_valid() and _len > 0:
		return _rd.buffer_get_data(buffer, 0, _len * _stride)
	return PackedByteArray()


## Slot's live range equals staging byte for byte (the
## CpuSink::verify assertion, against the real GPU buffer).
func verify_slot(slot: int) -> bool:
	if slot_element_count(slot) != _len:
		return false
	if _len == 0:
		return true
	return readback_slot(slot) == staging_bytes()


func shutdown() -> void:
	if _rd != null:
		for slot in _slots:
			TorkRdCommon.free_rid(_rd, slot["buffer"])
	_slots.clear()
	_rd = null
	_stride = 0
	_len = 0
	_capacity = 0
	_staging.clear()
	_current_slot = -1
