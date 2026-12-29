/* ------------------------------------------------------------
author: "AeonCoreX"
license: "MIT"
name: "tork_water"
Code generated with Faust 2.70.3 (https://faust.grame.fr)
Compilation options: -lang rust -ct 1 -cn WaterDsp -es 1 -mcd 16 -mdd 1024 -mdy 33 -single -ftz 0
------------------------------------------------------------ */


pub struct WaterDspSIG0 {
	iVec0: [i32;2],
	iRec1: [i32;2],
}

impl WaterDspSIG0 {
	
	fn get_num_inputsWaterDspSIG0(&self) -> i32 {
		return 0;
	}
	fn get_num_outputsWaterDspSIG0(&self) -> i32 {
		return 1;
	}
	
	fn instance_initWaterDspSIG0(&mut self, sample_rate: i32) {
		for l0 in 0..2 {
			self.iVec0[l0 as usize] = 0;
		}
		for l1 in 0..2 {
			self.iRec1[l1 as usize] = 0;
		}
	}
	
	fn fillWaterDspSIG0(&mut self, count: i32, table: &mut[F32]) {
		for i1 in 0..count {
			self.iVec0[0] = 1;
			self.iRec1[0] = (i32::wrapping_add(self.iVec0[1], self.iRec1[1])) % 65536;
			table[i1 as usize] = F32::sin(9.58738e-05 * (self.iRec1[0]) as F32);
			self.iVec0[1] = self.iVec0[0];
			self.iRec1[1] = self.iRec1[0];
		}
	}

}


pub fn newWaterDspSIG0() -> WaterDspSIG0 { 
	WaterDspSIG0 {
		iVec0: [0;2],
		iRec1: [0;2],
	}
}
static mut ftbl0WaterDspSIG0: [F32;65536] = [0.0;65536];
fn WaterDsp_faustpower2_f(value: F32) -> F32 {
	return value * value;
}

#[cfg_attr(feature = "default-boxed", derive(default_boxed::DefaultBoxed))]
#[repr(C)]
pub struct WaterDsp {
	iVec1: [i32;2],
	fHslider0: F32,
	fSampleRate: i32,
	fConst1: F32,
	fRec2: [F32;2],
	fRec0: [F32;2],
	fConst2: F32,
	iRec4: [i32;2],
	fRec3: [F32;3],
	fConst3: F32,
	fRec7: [F32;2],
	fRec8: [F32;3],
	fVec2: [F32;2],
	fConst4: F32,
	fConst5: F32,
	fConst6: F32,
	fRec6: [F32;2],
	fHslider1: F32,
	fRec9: [F32;3],
	fRec11: [F32;3],
	fVec3: [F32;2],
	fRec10: [F32;2],
}

impl FaustDsp for WaterDsp {
	type T = F32;
		
	fn new() -> WaterDsp { 
		WaterDsp {
			iVec1: [0;2],
			fHslider0: 0.0,
			fSampleRate: 0,
			fConst1: 0.0,
			fRec2: [0.0;2],
			fRec0: [0.0;2],
			fConst2: 0.0,
			iRec4: [0;2],
			fRec3: [0.0;3],
			fConst3: 0.0,
			fRec7: [0.0;2],
			fRec8: [0.0;3],
			fVec2: [0.0;2],
			fConst4: 0.0,
			fConst5: 0.0,
			fConst6: 0.0,
			fRec6: [0.0;2],
			fHslider1: 0.0,
			fRec9: [0.0;3],
			fRec11: [0.0;3],
			fVec3: [0.0;2],
			fRec10: [0.0;2],
		}
	}
	fn metadata(&self, m: &mut dyn Meta) { 
		m.declare("author", r"AeonCoreX");
		m.declare("basics.lib/name", r"Faust Basic Element Library");
		m.declare("basics.lib/tabulateNd", r"Copyright (C) 2023 Bart Brouns <bart@magnetophon.nl>");
		m.declare("basics.lib/version", r"1.12.0");
		m.declare("compile_options", r"-lang rust -ct 1 -cn WaterDsp -es 1 -mcd 16 -mdd 1024 -mdy 33 -single -ftz 0");
		m.declare("filename", r"water.dsp");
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
		m.declare("filters.lib/resonlp:author", r"Julius O. Smith III");
		m.declare("filters.lib/resonlp:copyright", r"Copyright (C) 2003-2019 by Julius O. Smith III <jos@ccrma.stanford.edu>");
		m.declare("filters.lib/resonlp:license", r"MIT-style STK-4.3 license");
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
		m.declare("name", r"tork_water");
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
		let mut sig0: WaterDspSIG0 = newWaterDspSIG0();
		sig0.instance_initWaterDspSIG0(sample_rate);
		sig0.fillWaterDspSIG0(65536, unsafe { &mut ftbl0WaterDspSIG0 });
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
			self.fRec0[l4 as usize] = 0.0;
		}
		for l5 in 0..2 {
			self.iRec4[l5 as usize] = 0;
		}
		for l6 in 0..3 {
			self.fRec3[l6 as usize] = 0.0;
		}
		for l7 in 0..2 {
			self.fRec7[l7 as usize] = 0.0;
		}
		for l8 in 0..3 {
			self.fRec8[l8 as usize] = 0.0;
		}
		for l9 in 0..2 {
			self.fVec2[l9 as usize] = 0.0;
		}
		for l10 in 0..2 {
			self.fRec6[l10 as usize] = 0.0;
		}
		for l11 in 0..3 {
			self.fRec9[l11 as usize] = 0.0;
		}
		for l12 in 0..3 {
			self.fRec11[l12 as usize] = 0.0;
		}
		for l13 in 0..2 {
			self.fVec3[l13 as usize] = 0.0;
		}
		for l14 in 0..2 {
			self.fRec10[l14 as usize] = 0.0;
		}
	}
	fn instance_constants(&mut self, sample_rate: i32) {
		self.fSampleRate = sample_rate;
		let mut fConst0: F32 = F32::min(1.92e+05, F32::max(1.0, (self.fSampleRate) as F32));
		self.fConst1 = 1.0 / fConst0;
		self.fConst2 = 3.1415927 / fConst0;
		self.fConst3 = 0.31 / fConst0;
		self.fConst4 = 1.0 / F32::tan(785.3982 / fConst0);
		self.fConst5 = 1.0 - self.fConst4;
		self.fConst6 = 1.0 / (self.fConst4 + 1.0);
	}
	fn instance_init(&mut self, sample_rate: i32) {
		self.instance_constants(sample_rate);
		self.instance_reset_params();
		self.instance_clear();
	}
	fn init(&mut self, sample_rate: i32) {
		WaterDsp::class_init(sample_rate);
		self.instance_init(sample_rate);
	}
	
	fn build_user_interface(&self, ui_interface: &mut dyn UI<Self::T>) {
		Self::build_user_interface_static(ui_interface);
	}
	
	fn build_user_interface_static(ui_interface: &mut dyn UI<Self::T>) {
		ui_interface.open_vertical_box("tork_water");
		ui_interface.add_horizontal_slider("flow", ParamIndex(0), 0.5, 0.0, 1.0, 0.01);
		ui_interface.add_horizontal_slider("level", ParamIndex(1), 0.8, 0.0, 1.0, 0.01);
		ui_interface.close_box();
	}
	
	fn get_param(&self, param: ParamIndex) -> Option<Self::T> {
		match param.0 {
			0 => Some(self.fHslider0),
			1 => Some(self.fHslider1),
			_ => None,
		}
	}
	
	fn set_param(&mut self, param: ParamIndex, value: Self::T) {
		match param.0 {
			0 => { self.fHslider0 = value }
			1 => { self.fHslider1 = value }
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
		let mut fSlow1: F32 = self.fConst1 * (0.2 * fSlow0 + 0.11);
		let mut fSlow2: F32 = F32::tan(self.fConst2 * (1.6e+03 * fSlow0 + 5e+02));
		let mut fSlow3: F32 = 2.0 * (1.0 - 1.0 / WaterDsp_faustpower2_f(fSlow2));
		let mut fSlow4: F32 = 1.0 / fSlow2;
		let mut fSlow5: F32 = (fSlow4 + -1.4142135) / fSlow2 + 1.0;
		let mut fSlow6: F32 = 1.0 / ((fSlow4 + 1.4142135) / fSlow2 + 1.0);
		let mut fSlow7: F32 = self.fHslider1 * (0.26 * fSlow0 + 0.03);
		let zipped_iterators = outputs0.zip(outputs1);
		for (output0, output1) in zipped_iterators {
			self.iVec1[0] = 1;
			let mut iTemp0: i32 = i32::wrapping_sub(1, self.iVec1[1]);
			let mut fTemp1: F32 = if iTemp0 != 0 {0.0} else {fSlow1 + self.fRec2[1]};
			self.fRec2[0] = fTemp1 - F32::floor(fTemp1);
			self.fRec0[0] = 0.9995 * self.fRec0[1] + 0.00025 * (unsafe { ftbl0WaterDspSIG0[(std::cmp::max(0, std::cmp::min((65536.0 * self.fRec2[0]) as i32, 65535))) as usize] } + 1.0);
			let mut fTemp2: F32 = 0.3 * self.fRec0[0] + 0.7;
			let mut iTemp3: i32 = i32::wrapping_mul(1103515245, i32::wrapping_add(self.iRec4[1], 12345));
			self.iRec4[0] = i32::wrapping_mul(1103515245, i32::wrapping_add(iTemp3, 12345));
			let mut iRec5: i32 = iTemp3;
			let mut fTemp4: F32 = 4.656613e-10 * (self.iRec4[0]) as F32;
			self.fRec3[0] = fTemp4 - fSlow6 * (fSlow5 * self.fRec3[2] + fSlow3 * self.fRec3[1]);
			let mut fTemp5: F32 = if iTemp0 != 0 {0.0} else {self.fConst3 + self.fRec7[1]};
			self.fRec7[0] = fTemp5 - F32::floor(fTemp5);
			let mut fTemp6: F32 = F32::tan(self.fConst2 * (5e+02 * (unsafe { ftbl0WaterDspSIG0[(std::cmp::max(0, std::cmp::min((65536.0 * self.fRec7[0]) as i32, 65535))) as usize] } + 1.0) + 4e+02));
			let mut fTemp7: F32 = 1.0 / fTemp6;
			let mut fTemp8: F32 = (fTemp7 + 0.16666667) / fTemp6 + 1.0;
			let mut fTemp9: F32 = 1.0 - 1.0 / WaterDsp_faustpower2_f(fTemp6);
			let mut fTemp10: F32 = (fTemp7 + -0.16666667) / fTemp6 + 1.0;
			self.fRec8[0] = fTemp4 - (self.fRec8[2] * fTemp10 + 2.0 * self.fRec8[1] * fTemp9) / fTemp8;
			let mut fTemp11: F32 = (0.6 * self.fRec8[0] + 1.2 * self.fRec8[1] + 0.6 * self.fRec8[2]) / fTemp8;
			self.fVec2[0] = fTemp11;
			self.fRec6[0] = -(self.fConst6 * (self.fConst5 * self.fRec6[1] - self.fConst4 * (fTemp11 - self.fVec2[1])));
			*output0 = fSlow7 * (self.fRec6[0] + fSlow6 * (self.fRec3[2] + self.fRec3[0] + 2.0 * self.fRec3[1])) * fTemp2;
			let mut fTemp12: F32 = 4.656613e-10 * (iRec5) as F32;
			self.fRec9[0] = fTemp12 - fSlow6 * (fSlow5 * self.fRec9[2] + fSlow3 * self.fRec9[1]);
			self.fRec11[0] = fTemp12 - (fTemp10 * self.fRec11[2] + 2.0 * fTemp9 * self.fRec11[1]) / fTemp8;
			let mut fTemp13: F32 = (0.6 * self.fRec11[0] + 1.2 * self.fRec11[1] + 0.6 * self.fRec11[2]) / fTemp8;
			self.fVec3[0] = fTemp13;
			self.fRec10[0] = -(self.fConst6 * (self.fConst5 * self.fRec10[1] - self.fConst4 * (fTemp13 - self.fVec3[1])));
			*output1 = fSlow7 * fTemp2 * (self.fRec10[0] + fSlow6 * (self.fRec9[2] + self.fRec9[0] + 2.0 * self.fRec9[1]));
			self.iVec1[1] = self.iVec1[0];
			self.fRec2[1] = self.fRec2[0];
			self.fRec0[1] = self.fRec0[0];
			self.iRec4[1] = self.iRec4[0];
			self.fRec3[2] = self.fRec3[1];
			self.fRec3[1] = self.fRec3[0];
			self.fRec7[1] = self.fRec7[0];
			self.fRec8[2] = self.fRec8[1];
			self.fRec8[1] = self.fRec8[0];
			self.fVec2[1] = self.fVec2[0];
			self.fRec6[1] = self.fRec6[0];
			self.fRec9[2] = self.fRec9[1];
			self.fRec9[1] = self.fRec9[0];
			self.fRec11[2] = self.fRec11[1];
			self.fRec11[1] = self.fRec11[0];
			self.fVec3[1] = self.fVec3[0];
			self.fRec10[1] = self.fRec10[0];
		}
	}

}

