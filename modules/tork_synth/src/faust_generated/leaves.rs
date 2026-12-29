/* ------------------------------------------------------------
author: "AeonCoreX"
license: "MIT"
name: "tork_leaves"
Code generated with Faust 2.70.3 (https://faust.grame.fr)
Compilation options: -lang rust -ct 1 -cn LeavesDsp -es 1 -mcd 16 -mdd 1024 -mdy 33 -single -ftz 0
------------------------------------------------------------ */


pub struct LeavesDspSIG0 {
	iVec0: [i32;2],
	iRec1: [i32;2],
}

impl LeavesDspSIG0 {
	
	fn get_num_inputsLeavesDspSIG0(&self) -> i32 {
		return 0;
	}
	fn get_num_outputsLeavesDspSIG0(&self) -> i32 {
		return 1;
	}
	
	fn instance_initLeavesDspSIG0(&mut self, sample_rate: i32) {
		for l0 in 0..2 {
			self.iVec0[l0 as usize] = 0;
		}
		for l1 in 0..2 {
			self.iRec1[l1 as usize] = 0;
		}
	}
	
	fn fillLeavesDspSIG0(&mut self, count: i32, table: &mut[F32]) {
		for i1 in 0..count {
			self.iVec0[0] = 1;
			self.iRec1[0] = (i32::wrapping_add(self.iVec0[1], self.iRec1[1])) % 65536;
			table[i1 as usize] = F32::sin(9.58738e-05 * (self.iRec1[0]) as F32);
			self.iVec0[1] = self.iVec0[0];
			self.iRec1[1] = self.iRec1[0];
		}
	}

}


pub fn newLeavesDspSIG0() -> LeavesDspSIG0 { 
	LeavesDspSIG0 {
		iVec0: [0;2],
		iRec1: [0;2],
	}
}
static mut ftbl0LeavesDspSIG0: [F32;65536] = [0.0;65536];
fn LeavesDsp_faustpower2_f(value: F32) -> F32 {
	return value * value;
}

#[cfg_attr(feature = "default-boxed", derive(default_boxed::DefaultBoxed))]
#[repr(C)]
pub struct LeavesDsp {
	iVec1: [i32;2],
	fHslider0: F32,
	fSampleRate: i32,
	fConst1: F32,
	fRec2: [F32;2],
	fConst2: F32,
	fRec3: [F32;2],
	fRec0: [F32;2],
	fConst3: F32,
	fConst6: F32,
	iRec6: [i32;2],
	fVec2: [F32;2],
	fConst7: F32,
	fConst8: F32,
	fRec5: [F32;2],
	fRec4: [F32;3],
	fHslider1: F32,
	fVec3: [F32;2],
	fRec9: [F32;2],
	fRec8: [F32;3],
}

impl FaustDsp for LeavesDsp {
	type T = F32;
		
	fn new() -> LeavesDsp { 
		LeavesDsp {
			iVec1: [0;2],
			fHslider0: 0.0,
			fSampleRate: 0,
			fConst1: 0.0,
			fRec2: [0.0;2],
			fConst2: 0.0,
			fRec3: [0.0;2],
			fRec0: [0.0;2],
			fConst3: 0.0,
			fConst6: 0.0,
			iRec6: [0;2],
			fVec2: [0.0;2],
			fConst7: 0.0,
			fConst8: 0.0,
			fRec5: [0.0;2],
			fRec4: [0.0;3],
			fHslider1: 0.0,
			fVec3: [0.0;2],
			fRec9: [0.0;2],
			fRec8: [0.0;3],
		}
	}
	fn metadata(&self, m: &mut dyn Meta) { 
		m.declare("author", r"AeonCoreX");
		m.declare("basics.lib/name", r"Faust Basic Element Library");
		m.declare("basics.lib/tabulateNd", r"Copyright (C) 2023 Bart Brouns <bart@magnetophon.nl>");
		m.declare("basics.lib/version", r"1.12.0");
		m.declare("compile_options", r"-lang rust -ct 1 -cn LeavesDsp -es 1 -mcd 16 -mdd 1024 -mdy 33 -single -ftz 0");
		m.declare("filename", r"leaves.dsp");
		m.declare("filters.lib/fir:author", r"Julius O. Smith III");
		m.declare("filters.lib/fir:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/fir:license", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/highpass:author", r"Julius O. Smith III");
		m.declare("filters.lib/highpass:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/iir:author", r"Julius O. Smith III");
		m.declare("filters.lib/iir:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/iir:license", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/lowpass0_highpass1", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/lowpass0_highpass1:author", r"Julius O. Smith III");
		m.declare("filters.lib/lowpass:author", r"Julius O. Smith III");
		m.declare("filters.lib/lowpass:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/lowpass:license", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/name", r"Faust Filters Library");
		m.declare("filters.lib/tf1:author", r"Julius O. Smith III");
		m.declare("filters.lib/tf1:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/tf1:license", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/tf1s:author", r"Julius O. Smith III");
		m.declare("filters.lib/tf1s:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/tf1s:license", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/tf2:author", r"Julius O. Smith III");
		m.declare("filters.lib/tf2:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/tf2:license", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/tf2s:author", r"Julius O. Smith III");
		m.declare("filters.lib/tf2s:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/tf2s:license", r"MIT-style STK-4.3 license");
		m.declare("filters.lib/version", r"1.3.0");
		m.declare("license", r"MIT");
		m.declare("maths.lib/author", r"GRAME");
		m.declare("maths.lib/copyright", r"GRAME");
		m.declare("maths.lib/license", r"LGPL with exception");
		m.declare("maths.lib/name", r"Faust Math Library");
		m.declare("maths.lib/version", r"2.7.0");
		m.declare("name", r"tork_leaves");
		m.declare("noises.lib/name", r"Faust Noise Generator Library");
		m.declare("noises.lib/version", r"1.4.0");
		m.declare("oscillators.lib/name", r"Faust Oscillator Library");
		m.declare("oscillators.lib/version", r"1.5.0");
		m.declare("platform.lib/name", r"Generic Platform Library");
		m.declare("platform.lib/version", r"1.3.0");
	}

	fn get_sample_rate(&self) -> i32 {
		return self.fSampleRate;
	}
	fn get_num_inputs(&self) -> i32 {
		return 0;
	}
	fn get_num_outputs(&self) -> i32 {
		return 2;
	}
	
	fn class_init(sample_rate: i32) {
		let mut sig0: LeavesDspSIG0 = newLeavesDspSIG0();
		sig0.instance_initLeavesDspSIG0(sample_rate);
		sig0.fillLeavesDspSIG0(65536, unsafe { &mut ftbl0LeavesDspSIG0 });
	}
	fn instance_reset_params(&mut self) {
		self.fHslider0 = 0.5;
		self.fHslider1 = 0.8;
	}
	fn instance_clear(&mut self) {
		for l2 in 0..2 {
			self.iVec1[l2 as usize] = 0;
		}
		for l3 in 0..2 {
			self.fRec2[l3 as usize] = 0.0;
		}
		for l4 in 0..2 {
			self.fRec3[l4 as usize] = 0.0;
		}
		for l5 in 0..2 {
			self.fRec0[l5 as usize] = 0.0;
		}
		for l6 in 0..2 {
			self.iRec6[l6 as usize] = 0;
		}
		for l7 in 0..2 {
			self.fVec2[l7 as usize] = 0.0;
		}
		for l8 in 0..2 {
			self.fRec5[l8 as usize] = 0.0;
		}
		for l9 in 0..3 {
			self.fRec4[l9 as usize] = 0.0;
		}
		for l10 in 0..2 {
			self.fVec3[l10 as usize] = 0.0;
		}
		for l11 in 0..2 {
			self.fRec9[l11 as usize] = 0.0;
		}
		for l12 in 0..3 {
			self.fRec8[l12 as usize] = 0.0;
		}
	}
	fn instance_constants(&mut self, sample_rate: i32) {
		self.fSampleRate = sample_rate;
		let mut fConst0: F32 = F32::min(1.92e+05, F32::max(1.0, (self.fSampleRate) as F32));
		self.fConst1 = 1.0 / fConst0;
		self.fConst2 = 0.07 / fConst0;
		self.fConst3 = 3.1415927 / fConst0;
		let mut fConst4: F32 = F32::tan(1099.5574 / fConst0);
		let mut fConst5: F32 = 1.0 / fConst4;
		self.fConst6 = 1.0 - fConst5;
		self.fConst7 = 4.656613e-10 / fConst4;
		self.fConst8 = 1.0 / (fConst5 + 1.0);
	}
	fn instance_init(&mut self, sample_rate: i32) {
		self.instance_constants(sample_rate);
		self.instance_reset_params();
		self.instance_clear();
	}
	fn init(&mut self, sample_rate: i32) {
		LeavesDsp::class_init(sample_rate);
		self.instance_init(sample_rate);
	}
	
	fn build_user_interface(&self, ui_interface: &mut dyn UI<Self::T>) {
		Self::build_user_interface_static(ui_interface);
	}
	
	fn build_user_interface_static(ui_interface: &mut dyn UI<Self::T>) {
		ui_interface.open_vertical_box("tork_leaves");
		ui_interface.add_horizontal_slider("level", ParamIndex(0), 0.8, 0.0, 1.0, 0.01);
		ui_interface.add_horizontal_slider("wind", ParamIndex(1), 0.5, 0.0, 1.0, 0.01);
		ui_interface.close_box();
	}
	
	fn get_param(&self, param: ParamIndex) -> Option<Self::T> {
		match param.0 {
			1 => Some(self.fHslider0),
			0 => Some(self.fHslider1),
			_ => None,
		}
	}
	
	fn set_param(&mut self, param: ParamIndex, value: Self::T) {
		match param.0 {
			1 => { self.fHslider0 = value }
			0 => { self.fHslider1 = value }
			_ => {}
		}
	}
	
	fn compute(&mut self, count: i32, inputs: &[&[Self::T]], outputs: &mut[&mut[Self::T]]) {
		let (outputs0, outputs1) = if let [outputs0, outputs1, ..] = outputs {
			let outputs0 = outputs0[..count as usize].iter_mut();
			let outputs1 = outputs1[..count as usize].iter_mut();
			(outputs0, outputs1)
		} else {
			panic!("wrong number of outputs");
		};
		let mut fSlow0: F32 = self.fHslider0;
		let mut fSlow1: F32 = self.fConst1 * (0.05 * fSlow0 + 0.013);
		let mut fSlow2: F32 = 5.2e+03 * fSlow0;
		let mut fSlow3: F32 = 0.3 * fSlow0;
		let mut fSlow4: F32 = self.fHslider1;
		let zipped_iterators = outputs0.zip(outputs1);
		for (output0, output1) in zipped_iterators {
			self.iVec1[0] = 1;
			let mut iTemp0: i32 = i32::wrapping_sub(1, self.iVec1[1]);
			let mut fTemp1: F32 = if iTemp0 != 0 {0.0} else {fSlow1 + self.fRec2[1]};
			self.fRec2[0] = fTemp1 - F32::floor(fTemp1);
			let mut fTemp2: F32 = if iTemp0 != 0 {0.0} else {self.fConst2 + self.fRec3[1]};
			self.fRec3[0] = fTemp2 - F32::floor(fTemp2);
			self.fRec0[0] = 0.9995 * self.fRec0[1] + 0.0005 * F32::max(0.0, F32::min(1.0, 0.32 * unsafe { ftbl0LeavesDspSIG0[(std::cmp::max(0, std::cmp::min((65536.0 * self.fRec3[0]) as i32, 65535))) as usize] } + 0.18 * unsafe { ftbl0LeavesDspSIG0[(std::cmp::max(0, std::cmp::min((65536.0 * self.fRec2[0]) as i32, 65535))) as usize] } + 0.5));
			let mut fTemp3: F32 = F32::tan(self.fConst3 * (fSlow2 * self.fRec0[0] + 7e+02));
			let mut fTemp4: F32 = 1.0 / fTemp3;
			let mut fTemp5: F32 = (fTemp4 + 1.4142135) / fTemp3 + 1.0;
			let mut fTemp6: F32 = fSlow3 * self.fRec0[0] + 0.04;
			let mut fTemp7: F32 = 1.0 - 1.0 / LeavesDsp_faustpower2_f(fTemp3);
			let mut fTemp8: F32 = (fTemp4 + -1.4142135) / fTemp3 + 1.0;
			let mut iTemp9: i32 = i32::wrapping_mul(1103515245, i32::wrapping_add(self.iRec6[1], 12345));
			self.iRec6[0] = i32::wrapping_mul(1103515245, i32::wrapping_add(iTemp9, 12345));
			let mut iRec7: i32 = iTemp9;
			let mut fTemp10: F32 = (self.iRec6[0]) as F32;
			self.fVec2[0] = fTemp10;
			self.fRec5[0] = self.fConst8 * (self.fConst7 * (fTemp10 - self.fVec2[1]) - self.fConst6 * self.fRec5[1]);
			self.fRec4[0] = self.fRec5[0] - (self.fRec4[2] * fTemp8 + 2.0 * self.fRec4[1] * fTemp7) / fTemp5;
			*output0 = fSlow4 * ((self.fRec4[2] + self.fRec4[0] + 2.0 * self.fRec4[1]) * fTemp6 / fTemp5);
			let mut fTemp11: F32 = (iRec7) as F32;
			self.fVec3[0] = fTemp11;
			self.fRec9[0] = self.fConst8 * (self.fConst7 * (fTemp11 - self.fVec3[1]) - self.fConst6 * self.fRec9[1]);
			self.fRec8[0] = self.fRec9[0] - (fTemp8 * self.fRec8[2] + 2.0 * fTemp7 * self.fRec8[1]) / fTemp5;
			*output1 = fSlow4 * (fTemp6 * (self.fRec8[2] + self.fRec8[0] + 2.0 * self.fRec8[1]) / fTemp5);
			self.iVec1[1] = self.iVec1[0];
			self.fRec2[1] = self.fRec2[0];
			self.fRec3[1] = self.fRec3[0];
			self.fRec0[1] = self.fRec0[0];
			self.iRec6[1] = self.iRec6[0];
			self.fVec2[1] = self.fVec2[0];
			self.fRec5[1] = self.fRec5[0];
			self.fRec4[2] = self.fRec4[1];
			self.fRec4[1] = self.fRec4[0];
			self.fVec3[1] = self.fVec3[0];
			self.fRec9[1] = self.fRec9[0];
			self.fRec8[2] = self.fRec8[1];
			self.fRec8[1] = self.fRec8[0];
		}
	}

}

