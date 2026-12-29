//! Mirror errors. Every failure is loud and leaves state
//! unchanged where the caller might retry (a failed plan or a
//! refused bridge queue never drops dirty ranges).

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VramError {
    /// Element stride was zero.
    ZeroStride,
    /// Alignment was zero or not a power of two.
    BadAlignment { alignment: usize },
    /// Stride is not a multiple of the alignment, so element
    /// offsets would not stay aligned.
    StrideNotAligned { stride: usize, alignment: usize },
    /// Encoded element size disagrees with the mirror stride.
    ElementSizeMismatch { expected: usize, actual: usize },
    /// Element index outside the live range.
    IndexOutOfBounds { index: usize, len: usize },
    /// Upload budget cannot fit even one element while dirty
    /// ranges are pending; planning would make no progress.
    BudgetTooSmall { budget: usize, stride: usize },
    /// The next ring slot is still in flight on the GPU (its
    /// fence has not completed). Wait for the fence or use
    /// triple buffering; the mirror never overwrites a buffer
    /// the GPU may still be reading.
    SlotBusy {
        slot: usize,
        fence: u64,
        completed_fence: u64,
    },
    /// Plan does not belong to the mirror's current frame (already
    /// committed, or from another mirror/frame).
    StalePlan { plan_frame: u64, current_frame: u64 },
    /// Capacity arithmetic overflowed.
    Overflow,
}

impl fmt::Display for VramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VramError::ZeroStride => write!(f, "element stride is zero"),
            VramError::BadAlignment { alignment } => {
                write!(f, "alignment {alignment} is not a power of two")
            }
            VramError::StrideNotAligned { stride, alignment } => {
                write!(
                    f,
                    "stride {stride} is not a multiple of alignment {alignment}"
                )
            }
            VramError::ElementSizeMismatch { expected, actual } => {
                write!(f, "element is {actual} bytes, mirror stride is {expected}")
            }
            VramError::IndexOutOfBounds { index, len } => {
                write!(f, "element index {index} out of bounds (len {len})")
            }
            VramError::BudgetTooSmall { budget, stride } => {
                write!(
                    f,
                    "upload budget {budget} bytes cannot fit one {stride}-byte element"
                )
            }
            VramError::SlotBusy {
                slot,
                fence,
                completed_fence,
            } => write!(
                f,
                "buffer slot {slot} still in flight (fence {fence}, completed {completed_fence})"
            ),
            VramError::StalePlan {
                plan_frame,
                current_frame,
            } => {
                write!(
                    f,
                    "upload plan is for frame {plan_frame}, mirror is at frame {current_frame}"
                )
            }
            VramError::Overflow => write!(f, "capacity arithmetic overflow"),
        }
    }
}
impl std::error::Error for VramError {}
