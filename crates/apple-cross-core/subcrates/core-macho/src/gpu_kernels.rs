// SPDX-License-Identifier: Apache-2.0
//! Pre-compiled zero-`nvcc` NVIDIA CUDA PTX (`sm_75`) and Vulkan 1.0 SPIR-V (`0x00010000`) compute shaders.
//! Verified bit-exact across CUDA PTX64 (`nvptx64`), Vulkan 1.0/1.3 SPIR-V, and CPU lockstep SIMD.

/// Embedded NVIDIA 64-bit PTX (`sm_75`, NUL-terminated for `cuModuleLoadData`).
/// Entrypoints: `gpu_dfa_monoid`, `gpu_dfa_mask`, `gpu_sha256_pages`, `gpu_aarch64_encode`.
pub const CUDA_PTX_SM75_NUL: &str = concat!(r####"//
// Emitted by LLVM NVPTX Back-End
//

.version 6.3
.target sm_75
.address_size 64

	// .globl	kern_dfa_monoid         // -- Begin function kern_dfa_monoid
.global .align 4 .b8 SHA256_K[256] = {152, 47, 138, 66, 145, 68, 55, 113, 207, 251, 192, 181, 165, 219, 181, 233, 91, 194, 86, 57, 241, 17, 241, 89, 164, 130, 63, 146, 213, 94, 28, 171, 152, 170, 7, 216, 1, 91, 131, 18, 190, 133, 49, 36, 195, 125, 12, 85, 116, 93, 190, 114, 254, 177, 222, 128, 167, 6, 220, 155, 116, 241, 155, 193, 193, 105, 155, 228, 134, 71, 190, 239, 198, 157, 193, 15, 204, 161, 12, 36, 111, 44, 233, 45, 170, 132, 116, 74, 220, 169, 176, 92, 218, 136, 249, 118, 82, 81, 62, 152, 109, 198, 49, 168, 200, 39, 3, 176, 199, 127, 89, 191, 243, 11, 224, 198, 71, 145, 167, 213, 81, 99, 202, 6, 103, 41, 41, 20, 133, 10, 183, 39, 56, 33, 27, 46, 252, 109, 44, 77, 19, 13, 56, 83, 84, 115, 10, 101, 187, 10, 106, 118, 46, 201, 194, 129, 133, 44, 114, 146, 161, 232, 191, 162, 75, 102, 26, 168, 112, 139, 75, 194, 163, 81, 108, 199, 25, 232, 146, 209, 36, 6, 153, 214, 133, 53, 14, 244, 112, 160, 106, 16, 22, 193, 164, 25, 8, 108, 55, 30, 76, 119, 72, 39, 181, 188, 176, 52, 179, 12, 28, 57, 74, 170, 216, 78, 79, 202, 156, 91, 243, 111, 46, 104, 238, 130, 143, 116, 111, 99, 165, 120, 20, 120, 200, 132, 8, 2, 199, 140, 250, 255, 190, 144, 235, 108, 80, 164, 247, 163, 249, 190, 242, 120, 113, 198};
                                        // @kern_dfa_monoid
.visible .func kern_dfa_monoid(
	.param .b64 kern_dfa_monoid_param_0,
	.param .b32 kern_dfa_monoid_param_1,
	.param .b32 kern_dfa_monoid_param_2,
	.param .b64 kern_dfa_monoid_param_3,
	.param .b32 kern_dfa_monoid_param_4
)
{
	.reg .pred 	%p<181>;
	.reg .b16 	%rs<20>;
	.reg .b32 	%r<178>;
	.reg .b64 	%rd<7>;

// %bb.0:                               // %entry
	ld.param.u32 	%r34, [kern_dfa_monoid_param_4];
	ld.param.u32 	%r35, [kern_dfa_monoid_param_2];
	setp.ge.u32 	%p1, %r34, %r35;
	@%p1 bra 	$L__BB0_36;
// %bb.1:                               // %if.end
	ld.param.u64 	%rd2, [kern_dfa_monoid_param_3];
	ld.param.u32 	%r33, [kern_dfa_monoid_param_1];
	shl.b32 	%r168, %r34, 6;
	add.s32 	%r38, %r168, 64;
	min.u32 	%r2, %r38, %r33;
	setp.ge.u32 	%p2, %r168, %r2;
	mov.b32 	%r166, 1985229328;
	mov.b32 	%r169, 8;
	@%p2 bra 	$L__BB0_35;
// %bb.2:                               // %for.body.preheader
	ld.param.u64 	%rd1, [kern_dfa_monoid_param_0];
	shl.b32 	%r165, %r34, 9;
	mov.b32 	%r169, 8;
	mov.b32 	%r166, 1985229328;
	bra.uni 	$L__BB0_3;
$L__BB0_33:                             // %sw.default.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r169, 7;
$L__BB0_34:                             // %step_dfa.exit
                                        //   in Loop: Header=BB0_3 Depth=1
	or.b32  	%r166, %r30, %r151;
	add.s32 	%r168, %r168, 1;
	add.s32 	%r165, %r165, 8;
	setp.eq.s32 	%p180, %r2, %r168;
	@%p180 bra 	$L__BB0_35;
$L__BB0_3:                              // %for.body
                                        // =>This Inner Loop Header: Depth=1
	mov.u32 	%r8, %r169;
	and.b32  	%r43, %r168, -4;
	cvt.u64.u32 	%rd3, %r43;
	add.s64 	%rd4, %rd1, %rd3;
	ld.u32 	%r44, [%rd4];
	and.b32  	%r45, %r165, 24;
	shr.u32 	%r46, %r44, %r45;
	and.b32  	%r47, %r46, 255;
	setp.eq.s32 	%p3, %r47, 39;
	selp.b32 	%r48, 0, 7, %p3;
	setp.eq.s32 	%p4, %r47, 92;
	selp.b32 	%r10, 8, %r48, %p4;
	setp.eq.s32 	%p5, %r47, 34;
	selp.b32 	%r49, 0, 5, %p5;
	selp.b32 	%r11, 6, %r49, %p4;
	setp.eq.s32 	%p6, %r47, 42;
	selp.b32 	%r12, 4, 3, %p6;
	setp.eq.s32 	%p7, %r47, 47;
	selp.b32 	%r13, 0, %r12, %p7;
	setp.eq.s32 	%p8, %r47, 10;
	selp.b32 	%r169, 0, 2, %p8;
	cvt.u16.u32 	%rs1, %r46;
	and.b32  	%r42, %r166, 15;
	mov.b32 	%r41, 5;
	setp.gt.s32 	%p9, %r42, 3;
	@%p9 bra 	$L__BB0_12;
// %bb.4:                               // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p15, %r42, 1;
	@%p15 bra 	$L__BB0_10;
// %bb.5:                               // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p18, %r42, 0;
	@%p18 bra 	$L__BB0_37;
// %bb.6:                               // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p19, %r42, 1;
	@%p19 bra 	$L__BB0_7;
	bra.uni 	$L__BB0_17;
$L__BB0_7:                              // %sw.bb7.i60
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs2, %rs1, 255;
	setp.gt.s16 	%p20, %rs2, 41;
	@%p20 bra 	$L__BB0_45;
// %bb.8:                               // %sw.bb7.i60
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p23, %rs2, 34;
	@%p23 bra 	$L__BB0_9;
// %bb.43:                              // %sw.bb7.i60
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p24, %rs2, 39;
	@%p24 bra 	$L__BB0_44;
	bra.uni 	$L__BB0_48;
$L__BB0_44:                             // %if.then18.i61
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r170, 7;
	bra.uni 	$L__BB0_49;
$L__BB0_12:                             // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p10, %r42, 5;
	@%p10 bra 	$L__BB0_15;
// %bb.13:                              // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p13, %r42, 4;
	mov.u32 	%r170, %r13;
	@%p13 bra 	$L__BB0_49;
// %bb.14:                              // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p14, %r42, 5;
	mov.u32 	%r170, %r11;
	@%p14 bra 	$L__BB0_49;
	bra.uni 	$L__BB0_17;
$L__BB0_10:                             // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p16, %r42, 2;
	mov.u32 	%r170, %r169;
	@%p16 bra 	$L__BB0_49;
// %bb.11:                              // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p17, %r42, 3;
	mov.u32 	%r170, %r12;
	@%p17 bra 	$L__BB0_49;
	bra.uni 	$L__BB0_17;
$L__BB0_15:                             // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p11, %r42, 6;
	mov.u32 	%r170, %r41;
	@%p11 bra 	$L__BB0_49;
// %bb.16:                              // %for.body
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p12, %r42, 7;
	mov.u32 	%r170, %r10;
	@%p12 bra 	$L__BB0_49;
$L__BB0_17:                             // %sw.default.i69
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r170, 7;
	bra.uni 	$L__BB0_49;
$L__BB0_37:                             // %sw.bb.i65
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs3, %rs1, 255;
	mov.b32 	%r170, 1;
	setp.eq.s16 	%p25, %rs3, 47;
	@%p25 bra 	$L__BB0_49;
// %bb.38:                              // %sw.bb.i65
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p26, %rs3, 39;
	@%p26 bra 	$L__BB0_41;
// %bb.39:                              // %sw.bb.i65
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p27, %rs3, 34;
	@%p27 bra 	$L__BB0_42;
// %bb.40:                              // %if.then2.i67
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r170, %r41;
	bra.uni 	$L__BB0_49;
$L__BB0_45:                             // %sw.bb7.i60
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r170, 2;
	setp.eq.s16 	%p21, %rs2, 47;
	@%p21 bra 	$L__BB0_49;
// %bb.46:                              // %sw.bb7.i60
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p22, %rs2, 42;
	@%p22 bra 	$L__BB0_48;
// %bb.47:                              // %if.then12.i63
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r170, 3;
	bra.uni 	$L__BB0_49;
$L__BB0_41:                             // %if.then5.i66
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r170, 7;
	bra.uni 	$L__BB0_49;
$L__BB0_42:                             // %if.end6.i68
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r170, 0;
	bra.uni 	$L__BB0_49;
$L__BB0_48:                             // %if.end19.i64
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r170, 0;
	bra.uni 	$L__BB0_49;
$L__BB0_9:                              // %if.then15.i62
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r170, %r41;
$L__BB0_49:                             // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	bfe.u32 	%r61, %r166, 4, 4;
	setp.gt.s32 	%p28, %r61, 3;
	@%p28 bra 	$L__BB0_58;
// %bb.50:                              // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p34, %r61, 1;
	@%p34 bra 	$L__BB0_56;
// %bb.51:                              // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p37, %r61, 0;
	@%p37 bra 	$L__BB0_70;
// %bb.52:                              // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p38, %r61, 1;
	@%p38 bra 	$L__BB0_53;
	bra.uni 	$L__BB0_63;
$L__BB0_53:                             // %sw.bb7.i60.1
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs4, %rs1, 255;
	setp.gt.s16 	%p39, %rs4, 41;
	@%p39 bra 	$L__BB0_66;
// %bb.54:                              // %sw.bb7.i60.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p42, %rs4, 34;
	@%p42 bra 	$L__BB0_55;
// %bb.64:                              // %sw.bb7.i60.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p43, %rs4, 39;
	@%p43 bra 	$L__BB0_65;
	bra.uni 	$L__BB0_68;
$L__BB0_65:                             // %if.then18.i61.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 7;
	bra.uni 	$L__BB0_76;
$L__BB0_58:                             // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p29, %r61, 5;
	@%p29 bra 	$L__BB0_61;
// %bb.59:                              // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p32, %r61, 4;
	mov.u32 	%r171, %r13;
	@%p32 bra 	$L__BB0_76;
// %bb.60:                              // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p33, %r61, 5;
	mov.u32 	%r171, %r11;
	@%p33 bra 	$L__BB0_76;
	bra.uni 	$L__BB0_63;
$L__BB0_56:                             // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p35, %r61, 2;
	mov.u32 	%r171, %r169;
	@%p35 bra 	$L__BB0_76;
// %bb.57:                              // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p36, %r61, 3;
	mov.u32 	%r171, %r12;
	@%p36 bra 	$L__BB0_76;
	bra.uni 	$L__BB0_63;
$L__BB0_61:                             // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p30, %r61, 6;
	mov.u32 	%r171, %r41;
	@%p30 bra 	$L__BB0_76;
// %bb.62:                              // %step_dfa.exit70
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s32 	%p31, %r61, 7;
	mov.u32 	%r171, %r10;
	@%p31 bra 	$L__BB0_63;
	bra.uni 	$L__BB0_76;
$L__BB0_63:                             // %sw.default.i69.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 7;
	bra.uni 	$L__BB0_76;
$L__BB0_70:                             // %sw.bb.i65.1
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs5, %rs1, 255;
	setp.eq.s16 	%p44, %rs5, 34;
	@%p44 bra 	$L__BB0_74;
// %bb.71:                              // %sw.bb.i65.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 1;
	setp.eq.s16 	%p45, %rs5, 47;
	@%p45 bra 	$L__BB0_76;
// %bb.72:                              // %sw.bb.i65.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p46, %rs5, 39;
	@%p46 bra 	$L__BB0_75;
// %bb.73:                              // %if.then5.i66.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 7;
	bra.uni 	$L__BB0_76;
$L__BB0_66:                             // %sw.bb7.i60.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p40, %rs4, 42;
	@%p40 bra 	$L__BB0_69;
// %bb.67:                              // %sw.bb7.i60.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 2;
	setp.eq.s16 	%p41, %rs4, 47;
	@%p41 bra 	$L__BB0_76;
$L__BB0_68:                             // %if.end19.i64.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 0;
	bra.uni 	$L__BB0_76;
$L__BB0_74:                             // %if.then2.i67.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r171, %r41;
	bra.uni 	$L__BB0_76;
$L__BB0_75:                             // %if.end6.i68.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 0;
	bra.uni 	$L__BB0_76;
$L__BB0_55:                             // %if.then15.i62.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r171, %r41;
	bra.uni 	$L__BB0_76;
$L__BB0_69:                             // %if.then12.i63.1
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r171, 3;
$L__BB0_76:                             // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	shl.b32 	%r74, %r171, 4;
	bfe.u32 	%r73, %r166, 8, 4;
	setp.gt.s32 	%p47, %r73, 3;
	@%p47 bra 	$L__BB0_85;
// %bb.77:                              // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p53, %r73, 1;
	@%p53 bra 	$L__BB0_83;
// %bb.78:                              // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p56, %r73, 0;
	@%p56 bra 	$L__BB0_97;
// %bb.79:                              // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p57, %r73, 1;
	@%p57 bra 	$L__BB0_80;
	bra.uni 	$L__BB0_90;
$L__BB0_80:                             // %sw.bb7.i60.2
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs6, %rs1, 255;
	setp.gt.s16 	%p58, %rs6, 41;
	@%p58 bra 	$L__BB0_93;
// %bb.81:                              // %sw.bb7.i60.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p61, %rs6, 34;
	@%p61 bra 	$L__BB0_82;
// %bb.91:                              // %sw.bb7.i60.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p62, %rs6, 39;
	@%p62 bra 	$L__BB0_92;
	bra.uni 	$L__BB0_95;
$L__BB0_92:                             // %if.then18.i61.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 7;
	bra.uni 	$L__BB0_103;
$L__BB0_85:                             // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p48, %r73, 5;
	@%p48 bra 	$L__BB0_88;
// %bb.86:                              // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p51, %r73, 4;
	mov.u32 	%r172, %r13;
	@%p51 bra 	$L__BB0_103;
// %bb.87:                              // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p52, %r73, 5;
	mov.u32 	%r172, %r11;
	@%p52 bra 	$L__BB0_103;
	bra.uni 	$L__BB0_90;
$L__BB0_83:                             // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p54, %r73, 2;
	mov.u32 	%r172, %r169;
	@%p54 bra 	$L__BB0_103;
// %bb.84:                              // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p55, %r73, 3;
	mov.u32 	%r172, %r12;
	@%p55 bra 	$L__BB0_103;
	bra.uni 	$L__BB0_90;
$L__BB0_88:                             // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p49, %r73, 6;
	mov.u32 	%r172, %r41;
	@%p49 bra 	$L__BB0_103;
// %bb.89:                              // %step_dfa.exit70.1
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s32 	%p50, %r73, 7;
	mov.u32 	%r172, %r10;
	@%p50 bra 	$L__BB0_90;
	bra.uni 	$L__BB0_103;
$L__BB0_90:                             // %sw.default.i69.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 7;
	bra.uni 	$L__BB0_103;
$L__BB0_97:                             // %sw.bb.i65.2
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs7, %rs1, 255;
	setp.eq.s16 	%p63, %rs7, 34;
	@%p63 bra 	$L__BB0_101;
// %bb.98:                              // %sw.bb.i65.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 1;
	setp.eq.s16 	%p64, %rs7, 47;
	@%p64 bra 	$L__BB0_103;
// %bb.99:                              // %sw.bb.i65.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p65, %rs7, 39;
	@%p65 bra 	$L__BB0_102;
// %bb.100:                             // %if.then5.i66.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 7;
	bra.uni 	$L__BB0_103;
$L__BB0_93:                             // %sw.bb7.i60.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p59, %rs6, 42;
	@%p59 bra 	$L__BB0_96;
// %bb.94:                              // %sw.bb7.i60.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 2;
	setp.eq.s16 	%p60, %rs6, 47;
	@%p60 bra 	$L__BB0_103;
$L__BB0_95:                             // %if.end19.i64.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 0;
	bra.uni 	$L__BB0_103;
$L__BB0_101:                            // %if.then2.i67.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r172, %r41;
	bra.uni 	$L__BB0_103;
$L__BB0_102:                            // %if.end6.i68.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 0;
	bra.uni 	$L__BB0_103;
$L__BB0_82:                             // %if.then15.i62.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r172, %r41;
	bra.uni 	$L__BB0_103;
$L__BB0_96:                             // %if.then12.i63.2
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r172, 3;
$L__BB0_103:                            // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	or.b32  	%r20, %r74, %r170;
	shl.b32 	%r87, %r172, 8;
	bfe.u32 	%r86, %r166, 12, 4;
	setp.gt.s32 	%p66, %r86, 3;
	@%p66 bra 	$L__BB0_112;
// %bb.104:                             // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p72, %r86, 1;
	@%p72 bra 	$L__BB0_110;
// %bb.105:                             // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p75, %r86, 0;
	@%p75 bra 	$L__BB0_124;
// %bb.106:                             // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p76, %r86, 1;
	@%p76 bra 	$L__BB0_107;
	bra.uni 	$L__BB0_117;
$L__BB0_107:                            // %sw.bb7.i60.3
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs8, %rs1, 255;
	setp.gt.s16 	%p77, %rs8, 41;
	@%p77 bra 	$L__BB0_120;
// %bb.108:                             // %sw.bb7.i60.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p80, %rs8, 34;
	@%p80 bra 	$L__BB0_109;
// %bb.118:                             // %sw.bb7.i60.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p81, %rs8, 39;
	@%p81 bra 	$L__BB0_119;
	bra.uni 	$L__BB0_122;
$L__BB0_119:                            // %if.then18.i61.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 7;
	bra.uni 	$L__BB0_130;
$L__BB0_112:                            // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p67, %r86, 5;
	@%p67 bra 	$L__BB0_115;
// %bb.113:                             // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p70, %r86, 4;
	mov.u32 	%r173, %r13;
	@%p70 bra 	$L__BB0_130;
// %bb.114:                             // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p71, %r86, 5;
	mov.u32 	%r173, %r11;
	@%p71 bra 	$L__BB0_130;
	bra.uni 	$L__BB0_117;
$L__BB0_110:                            // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p73, %r86, 2;
	mov.u32 	%r173, %r169;
	@%p73 bra 	$L__BB0_130;
// %bb.111:                             // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p74, %r86, 3;
	mov.u32 	%r173, %r12;
	@%p74 bra 	$L__BB0_130;
	bra.uni 	$L__BB0_117;
$L__BB0_115:                            // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p68, %r86, 6;
	mov.u32 	%r173, %r41;
	@%p68 bra 	$L__BB0_130;
// %bb.116:                             // %step_dfa.exit70.2
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s32 	%p69, %r86, 7;
	mov.u32 	%r173, %r10;
	@%p69 bra 	$L__BB0_117;
	bra.uni 	$L__BB0_130;
$L__BB0_117:                            // %sw.default.i69.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 7;
	bra.uni 	$L__BB0_130;
$L__BB0_124:                            // %sw.bb.i65.3
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs9, %rs1, 255;
	setp.eq.s16 	%p82, %rs9, 34;
	@%p82 bra 	$L__BB0_128;
// %bb.125:                             // %sw.bb.i65.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 1;
	setp.eq.s16 	%p83, %rs9, 47;
	@%p83 bra 	$L__BB0_130;
// %bb.126:                             // %sw.bb.i65.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p84, %rs9, 39;
	@%p84 bra 	$L__BB0_129;
// %bb.127:                             // %if.then5.i66.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 7;
	bra.uni 	$L__BB0_130;
$L__BB0_120:                            // %sw.bb7.i60.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p78, %rs8, 42;
	@%p78 bra 	$L__BB0_123;
// %bb.121:                             // %sw.bb7.i60.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 2;
	setp.eq.s16 	%p79, %rs8, 47;
	@%p79 bra 	$L__BB0_130;
$L__BB0_122:                            // %if.end19.i64.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 0;
	bra.uni 	$L__BB0_130;
$L__BB0_128:                            // %if.then2.i67.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r173, %r41;
	bra.uni 	$L__BB0_130;
$L__BB0_129:                            // %if.end6.i68.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 0;
	bra.uni 	$L__BB0_130;
$L__BB0_109:                            // %if.then15.i62.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r173, %r41;
	bra.uni 	$L__BB0_130;
$L__BB0_123:                            // %if.then12.i63.3
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r173, 3;
$L__BB0_130:                            // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	or.b32  	%r22, %r20, %r87;
	shl.b32 	%r100, %r173, 12;
	bfe.u32 	%r99, %r166, 16, 4;
	setp.gt.s32 	%p85, %r99, 3;
	@%p85 bra 	$L__BB0_139;
// %bb.131:                             // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p91, %r99, 1;
	@%p91 bra 	$L__BB0_137;
// %bb.132:                             // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p94, %r99, 0;
	@%p94 bra 	$L__BB0_151;
// %bb.133:                             // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p95, %r99, 1;
	@%p95 bra 	$L__BB0_134;
	bra.uni 	$L__BB0_144;
$L__BB0_134:                            // %sw.bb7.i60.4
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs10, %rs1, 255;
	setp.gt.s16 	%p96, %rs10, 41;
	@%p96 bra 	$L__BB0_147;
// %bb.135:                             // %sw.bb7.i60.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p99, %rs10, 34;
	@%p99 bra 	$L__BB0_136;
// %bb.145:                             // %sw.bb7.i60.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p100, %rs10, 39;
	@%p100 bra 	$L__BB0_146;
	bra.uni 	$L__BB0_149;
$L__BB0_146:                            // %if.then18.i61.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 7;
	bra.uni 	$L__BB0_157;
$L__BB0_139:                            // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p86, %r99, 5;
	@%p86 bra 	$L__BB0_142;
// %bb.140:                             // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p89, %r99, 4;
	mov.u32 	%r174, %r13;
	@%p89 bra 	$L__BB0_157;
// %bb.141:                             // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p90, %r99, 5;
	mov.u32 	%r174, %r11;
	@%p90 bra 	$L__BB0_157;
	bra.uni 	$L__BB0_144;
$L__BB0_137:                            // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p92, %r99, 2;
	mov.u32 	%r174, %r169;
	@%p92 bra 	$L__BB0_157;
// %bb.138:                             // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p93, %r99, 3;
	mov.u32 	%r174, %r12;
	@%p93 bra 	$L__BB0_157;
	bra.uni 	$L__BB0_144;
$L__BB0_142:                            // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p87, %r99, 6;
	mov.u32 	%r174, %r41;
	@%p87 bra 	$L__BB0_157;
// %bb.143:                             // %step_dfa.exit70.3
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s32 	%p88, %r99, 7;
	mov.u32 	%r174, %r10;
	@%p88 bra 	$L__BB0_144;
	bra.uni 	$L__BB0_157;
$L__BB0_144:                            // %sw.default.i69.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 7;
	bra.uni 	$L__BB0_157;
$L__BB0_151:                            // %sw.bb.i65.4
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs11, %rs1, 255;
	setp.eq.s16 	%p101, %rs11, 34;
	@%p101 bra 	$L__BB0_155;
// %bb.152:                             // %sw.bb.i65.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 1;
	setp.eq.s16 	%p102, %rs11, 47;
	@%p102 bra 	$L__BB0_157;
// %bb.153:                             // %sw.bb.i65.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p103, %rs11, 39;
	@%p103 bra 	$L__BB0_156;
// %bb.154:                             // %if.then5.i66.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 7;
	bra.uni 	$L__BB0_157;
$L__BB0_147:                            // %sw.bb7.i60.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p97, %rs10, 42;
	@%p97 bra 	$L__BB0_150;
// %bb.148:                             // %sw.bb7.i60.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 2;
	setp.eq.s16 	%p98, %rs10, 47;
	@%p98 bra 	$L__BB0_157;
$L__BB0_149:                            // %if.end19.i64.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 0;
	bra.uni 	$L__BB0_157;
$L__BB0_155:                            // %if.then2.i67.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r174, %r41;
	bra.uni 	$L__BB0_157;
$L__BB0_156:                            // %if.end6.i68.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 0;
	bra.uni 	$L__BB0_157;
$L__BB0_136:                            // %if.then15.i62.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r174, %r41;
	bra.uni 	$L__BB0_157;
$L__BB0_150:                            // %if.then12.i63.4
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r174, 3;
$L__BB0_157:                            // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	or.b32  	%r24, %r22, %r100;
	shl.b32 	%r113, %r174, 16;
	bfe.u32 	%r112, %r166, 20, 4;
	setp.gt.s32 	%p104, %r112, 3;
	@%p104 bra 	$L__BB0_166;
// %bb.158:                             // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p110, %r112, 1;
	@%p110 bra 	$L__BB0_164;
// %bb.159:                             // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p113, %r112, 0;
	@%p113 bra 	$L__BB0_178;
// %bb.160:                             // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p114, %r112, 1;
	@%p114 bra 	$L__BB0_161;
	bra.uni 	$L__BB0_171;
$L__BB0_161:                            // %sw.bb7.i60.5
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs12, %rs1, 255;
	setp.gt.s16 	%p115, %rs12, 41;
	@%p115 bra 	$L__BB0_174;
// %bb.162:                             // %sw.bb7.i60.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p118, %rs12, 34;
	@%p118 bra 	$L__BB0_163;
// %bb.172:                             // %sw.bb7.i60.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p119, %rs12, 39;
	@%p119 bra 	$L__BB0_173;
	bra.uni 	$L__BB0_176;
$L__BB0_173:                            // %if.then18.i61.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 7;
	bra.uni 	$L__BB0_184;
$L__BB0_166:                            // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p105, %r112, 5;
	@%p105 bra 	$L__BB0_169;
// %bb.167:                             // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p108, %r112, 4;
	mov.u32 	%r175, %r13;
	@%p108 bra 	$L__BB0_184;
// %bb.168:                             // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p109, %r112, 5;
	mov.u32 	%r175, %r11;
	@%p109 bra 	$L__BB0_184;
	bra.uni 	$L__BB0_171;
$L__BB0_164:                            // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p111, %r112, 2;
	mov.u32 	%r175, %r169;
	@%p111 bra 	$L__BB0_184;
// %bb.165:                             // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p112, %r112, 3;
	mov.u32 	%r175, %r12;
	@%p112 bra 	$L__BB0_184;
	bra.uni 	$L__BB0_171;
$L__BB0_169:                            // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p106, %r112, 6;
	mov.u32 	%r175, %r41;
	@%p106 bra 	$L__BB0_184;
// %bb.170:                             // %step_dfa.exit70.4
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s32 	%p107, %r112, 7;
	mov.u32 	%r175, %r10;
	@%p107 bra 	$L__BB0_171;
	bra.uni 	$L__BB0_184;
$L__BB0_171:                            // %sw.default.i69.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 7;
	bra.uni 	$L__BB0_184;
$L__BB0_178:                            // %sw.bb.i65.5
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs13, %rs1, 255;
	setp.eq.s16 	%p120, %rs13, 34;
	@%p120 bra 	$L__BB0_182;
// %bb.179:                             // %sw.bb.i65.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 1;
	setp.eq.s16 	%p121, %rs13, 47;
	@%p121 bra 	$L__BB0_184;
// %bb.180:                             // %sw.bb.i65.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p122, %rs13, 39;
	@%p122 bra 	$L__BB0_183;
// %bb.181:                             // %if.then5.i66.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 7;
	bra.uni 	$L__BB0_184;
$L__BB0_174:                            // %sw.bb7.i60.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p116, %rs12, 42;
	@%p116 bra 	$L__BB0_177;
// %bb.175:                             // %sw.bb7.i60.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 2;
	setp.eq.s16 	%p117, %rs12, 47;
	@%p117 bra 	$L__BB0_184;
$L__BB0_176:                            // %if.end19.i64.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 0;
	bra.uni 	$L__BB0_184;
$L__BB0_182:                            // %if.then2.i67.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r175, %r41;
	bra.uni 	$L__BB0_184;
$L__BB0_183:                            // %if.end6.i68.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 0;
	bra.uni 	$L__BB0_184;
$L__BB0_163:                            // %if.then15.i62.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r175, %r41;
	bra.uni 	$L__BB0_184;
$L__BB0_177:                            // %if.then12.i63.5
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r175, 3;
$L__BB0_184:                            // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	or.b32  	%r26, %r24, %r113;
	shl.b32 	%r126, %r175, 20;
	bfe.u32 	%r125, %r166, 24, 4;
	setp.gt.s32 	%p123, %r125, 3;
	@%p123 bra 	$L__BB0_193;
// %bb.185:                             // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p129, %r125, 1;
	@%p129 bra 	$L__BB0_191;
// %bb.186:                             // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p132, %r125, 0;
	@%p132 bra 	$L__BB0_205;
// %bb.187:                             // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p133, %r125, 1;
	@%p133 bra 	$L__BB0_188;
	bra.uni 	$L__BB0_198;
$L__BB0_188:                            // %sw.bb7.i60.6
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs14, %rs1, 255;
	setp.gt.s16 	%p134, %rs14, 41;
	@%p134 bra 	$L__BB0_201;
// %bb.189:                             // %sw.bb7.i60.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p137, %rs14, 34;
	@%p137 bra 	$L__BB0_190;
// %bb.199:                             // %sw.bb7.i60.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p138, %rs14, 39;
	@%p138 bra 	$L__BB0_200;
	bra.uni 	$L__BB0_203;
$L__BB0_200:                            // %if.then18.i61.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 7;
	bra.uni 	$L__BB0_211;
$L__BB0_193:                            // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p124, %r125, 5;
	@%p124 bra 	$L__BB0_196;
// %bb.194:                             // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p127, %r125, 4;
	mov.u32 	%r176, %r13;
	@%p127 bra 	$L__BB0_211;
// %bb.195:                             // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p128, %r125, 5;
	mov.u32 	%r176, %r11;
	@%p128 bra 	$L__BB0_211;
	bra.uni 	$L__BB0_198;
$L__BB0_191:                            // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p130, %r125, 2;
	mov.u32 	%r176, %r169;
	@%p130 bra 	$L__BB0_211;
// %bb.192:                             // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p131, %r125, 3;
	mov.u32 	%r176, %r12;
	@%p131 bra 	$L__BB0_211;
	bra.uni 	$L__BB0_198;
$L__BB0_196:                            // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p125, %r125, 6;
	mov.u32 	%r176, %r41;
	@%p125 bra 	$L__BB0_211;
// %bb.197:                             // %step_dfa.exit70.5
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s32 	%p126, %r125, 7;
	mov.u32 	%r176, %r10;
	@%p126 bra 	$L__BB0_198;
	bra.uni 	$L__BB0_211;
$L__BB0_198:                            // %sw.default.i69.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 7;
	bra.uni 	$L__BB0_211;
$L__BB0_205:                            // %sw.bb.i65.6
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs15, %rs1, 255;
	setp.eq.s16 	%p139, %rs15, 34;
	@%p139 bra 	$L__BB0_209;
// %bb.206:                             // %sw.bb.i65.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 1;
	setp.eq.s16 	%p140, %rs15, 47;
	@%p140 bra 	$L__BB0_211;
// %bb.207:                             // %sw.bb.i65.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p141, %rs15, 39;
	@%p141 bra 	$L__BB0_210;
// %bb.208:                             // %if.then5.i66.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 7;
	bra.uni 	$L__BB0_211;
$L__BB0_201:                            // %sw.bb7.i60.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p135, %rs14, 42;
	@%p135 bra 	$L__BB0_204;
// %bb.202:                             // %sw.bb7.i60.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 2;
	setp.eq.s16 	%p136, %rs14, 47;
	@%p136 bra 	$L__BB0_211;
$L__BB0_203:                            // %if.end19.i64.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 0;
	bra.uni 	$L__BB0_211;
$L__BB0_209:                            // %if.then2.i67.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r176, %r41;
	bra.uni 	$L__BB0_211;
$L__BB0_210:                            // %if.end6.i68.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 0;
	bra.uni 	$L__BB0_211;
$L__BB0_190:                            // %if.then15.i62.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r176, %r41;
	bra.uni 	$L__BB0_211;
$L__BB0_204:                            // %if.then12.i63.6
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r176, 3;
$L__BB0_211:                            // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	or.b32  	%r28, %r26, %r126;
	shl.b32 	%r139, %r176, 24;
	shr.u32 	%r138, %r166, 28;
	setp.gt.s32 	%p142, %r138, 3;
	@%p142 bra 	$L__BB0_220;
// %bb.212:                             // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p148, %r138, 1;
	@%p148 bra 	$L__BB0_218;
// %bb.213:                             // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p151, %r138, 0;
	@%p151 bra 	$L__BB0_232;
// %bb.214:                             // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p152, %r138, 1;
	@%p152 bra 	$L__BB0_215;
	bra.uni 	$L__BB0_225;
$L__BB0_215:                            // %sw.bb7.i60.7
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs16, %rs1, 255;
	setp.gt.s16 	%p153, %rs16, 41;
	@%p153 bra 	$L__BB0_228;
// %bb.216:                             // %sw.bb7.i60.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p156, %rs16, 34;
	@%p156 bra 	$L__BB0_217;
// %bb.226:                             // %sw.bb7.i60.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p157, %rs16, 39;
	@%p157 bra 	$L__BB0_227;
	bra.uni 	$L__BB0_230;
$L__BB0_227:                            // %if.then18.i61.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 7;
	bra.uni 	$L__BB0_238;
$L__BB0_220:                            // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p143, %r138, 5;
	@%p143 bra 	$L__BB0_223;
// %bb.221:                             // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p146, %r138, 4;
	mov.u32 	%r177, %r13;
	@%p146 bra 	$L__BB0_238;
// %bb.222:                             // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p147, %r138, 5;
	mov.u32 	%r177, %r11;
	@%p147 bra 	$L__BB0_238;
	bra.uni 	$L__BB0_225;
$L__BB0_218:                            // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p149, %r138, 2;
	mov.u32 	%r177, %r169;
	@%p149 bra 	$L__BB0_238;
// %bb.219:                             // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p150, %r138, 3;
	mov.u32 	%r177, %r12;
	@%p150 bra 	$L__BB0_238;
	bra.uni 	$L__BB0_225;
$L__BB0_223:                            // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p144, %r138, 6;
	mov.u32 	%r177, %r41;
	@%p144 bra 	$L__BB0_238;
// %bb.224:                             // %step_dfa.exit70.6
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s32 	%p145, %r138, 7;
	mov.u32 	%r177, %r10;
	@%p145 bra 	$L__BB0_225;
	bra.uni 	$L__BB0_238;
$L__BB0_225:                            // %sw.default.i69.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 7;
	bra.uni 	$L__BB0_238;
$L__BB0_232:                            // %sw.bb.i65.7
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs17, %rs1, 255;
	setp.eq.s16 	%p158, %rs17, 34;
	@%p158 bra 	$L__BB0_236;
// %bb.233:                             // %sw.bb.i65.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 1;
	setp.eq.s16 	%p159, %rs17, 47;
	@%p159 bra 	$L__BB0_238;
// %bb.234:                             // %sw.bb.i65.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p160, %rs17, 39;
	@%p160 bra 	$L__BB0_237;
// %bb.235:                             // %if.then5.i66.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 7;
	bra.uni 	$L__BB0_238;
$L__BB0_228:                            // %sw.bb7.i60.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p154, %rs16, 42;
	@%p154 bra 	$L__BB0_231;
// %bb.229:                             // %sw.bb7.i60.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 2;
	setp.eq.s16 	%p155, %rs16, 47;
	@%p155 bra 	$L__BB0_238;
$L__BB0_230:                            // %if.end19.i64.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 0;
	bra.uni 	$L__BB0_238;
$L__BB0_236:                            // %if.then2.i67.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r177, %r41;
	bra.uni 	$L__BB0_238;
$L__BB0_237:                            // %if.end6.i68.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 0;
	bra.uni 	$L__BB0_238;
$L__BB0_217:                            // %if.then15.i62.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r177, %r41;
	bra.uni 	$L__BB0_238;
$L__BB0_231:                            // %if.then12.i63.7
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r177, 3;
$L__BB0_238:                            // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	or.b32  	%r30, %r28, %r139;
	shl.b32 	%r151, %r177, 28;
	setp.gt.s32 	%p161, %r8, 3;
	@%p161 bra 	$L__BB0_244;
// %bb.239:                             // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p167, %r8, 1;
	@%p167 bra 	$L__BB0_242;
// %bb.240:                             // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p170, %r8, 0;
	@%p170 bra 	$L__BB0_18;
// %bb.241:                             // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p171, %r8, 1;
	@%p171 bra 	$L__BB0_24;
	bra.uni 	$L__BB0_33;
$L__BB0_24:                             // %sw.bb7.i
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs18, %rs1, 255;
	setp.gt.s16 	%p172, %rs18, 41;
	@%p172 bra 	$L__BB0_28;
// %bb.25:                              // %sw.bb7.i
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p175, %rs18, 34;
	@%p175 bra 	$L__BB0_31;
// %bb.26:                              // %sw.bb7.i
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p176, %rs18, 39;
	@%p176 bra 	$L__BB0_27;
	bra.uni 	$L__BB0_32;
$L__BB0_27:                             // %if.then18.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r169, 7;
	bra.uni 	$L__BB0_34;
$L__BB0_244:                            // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.gt.s32 	%p162, %r8, 5;
	@%p162 bra 	$L__BB0_247;
// %bb.245:                             // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p165, %r8, 4;
	mov.u32 	%r169, %r13;
	@%p165 bra 	$L__BB0_34;
// %bb.246:                             // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p166, %r8, 5;
	mov.u32 	%r169, %r11;
	@%p166 bra 	$L__BB0_34;
	bra.uni 	$L__BB0_33;
$L__BB0_242:                            // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p168, %r8, 2;
	@%p168 bra 	$L__BB0_34;
// %bb.243:                             // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p169, %r8, 3;
	mov.u32 	%r169, %r12;
	@%p169 bra 	$L__BB0_34;
	bra.uni 	$L__BB0_33;
$L__BB0_247:                            // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p163, %r8, 6;
	mov.u32 	%r169, %r41;
	@%p163 bra 	$L__BB0_34;
// %bb.248:                             // %step_dfa.exit70.7
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s32 	%p164, %r8, 7;
	mov.u32 	%r169, %r10;
	@%p164 bra 	$L__BB0_34;
	bra.uni 	$L__BB0_33;
$L__BB0_18:                             // %sw.bb.i
                                        //   in Loop: Header=BB0_3 Depth=1
	and.b16  	%rs19, %rs1, 255;
	mov.b32 	%r169, 1;
	setp.eq.s16 	%p177, %rs19, 47;
	@%p177 bra 	$L__BB0_34;
// %bb.19:                              // %sw.bb.i
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.eq.s16 	%p178, %rs19, 39;
	@%p178 bra 	$L__BB0_22;
// %bb.20:                              // %sw.bb.i
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p179, %rs19, 34;
	@%p179 bra 	$L__BB0_23;
// %bb.21:                              // %if.then2.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r169, %r41;
	bra.uni 	$L__BB0_34;
$L__BB0_28:                             // %sw.bb7.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r169, 2;
	setp.eq.s16 	%p173, %rs18, 47;
	@%p173 bra 	$L__BB0_34;
// %bb.29:                              // %sw.bb7.i
                                        //   in Loop: Header=BB0_3 Depth=1
	setp.ne.s16 	%p174, %rs18, 42;
	@%p174 bra 	$L__BB0_32;
// %bb.30:                              // %if.then12.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r169, 3;
	bra.uni 	$L__BB0_34;
$L__BB0_22:                             // %if.then5.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r169, 7;
	bra.uni 	$L__BB0_34;
$L__BB0_23:                             // %if.end6.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r169, 0;
	bra.uni 	$L__BB0_34;
$L__BB0_32:                             // %if.end19.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.b32 	%r169, 0;
	bra.uni 	$L__BB0_34;
$L__BB0_31:                             // %if.then15.i
                                        //   in Loop: Header=BB0_3 Depth=1
	mov.u32 	%r169, %r41;
	bra.uni 	$L__BB0_34;
$L__BB0_35:                             // %for.cond.cleanup
	shl.b32 	%r162, %r34, 1;
	mul.wide.u32 	%rd5, %r162, 4;
	add.s64 	%rd6, %rd2, %rd5;
	st.u32 	[%rd6], %r166;
	st.u32 	[%rd6+4], %r169;
$L__BB0_36:                             // %return
	ret;
                                        // -- End function
}
	// .globl	kern_dfa_mask           // -- Begin function kern_dfa_mask
.visible .func kern_dfa_mask(
	.param .b64 kern_dfa_mask_param_0,
	.param .b32 kern_dfa_mask_param_1,
	.param .b32 kern_dfa_mask_param_2,
	.param .b64 kern_dfa_mask_param_3,
	.param .b64 kern_dfa_mask_param_4,
	.param .b64 kern_dfa_mask_param_5,
	.param .b32 kern_dfa_mask_param_6
)                                       // @kern_dfa_mask
{
	.reg .pred 	%p<56>;
	.reg .b16 	%rs<9>;
	.reg .b32 	%r<104>;
	.reg .b64 	%rd<16>;

// %bb.0:                               // %entry
	ld.param.u32 	%r43, [kern_dfa_mask_param_6];
	ld.param.u32 	%r44, [kern_dfa_mask_param_2];
	setp.ge.u32 	%p1, %r43, %r44;
	@%p1 bra 	$L__BB1_7;
// %bb.1:                               // %if.end
	ld.param.u64 	%rd6, [kern_dfa_mask_param_5];
	ld.param.u64 	%rd5, [kern_dfa_mask_param_4];
	ld.param.u64 	%rd4, [kern_dfa_mask_param_3];
	ld.param.u32 	%r42, [kern_dfa_mask_param_1];
	ld.param.u64 	%rd3, [kern_dfa_mask_param_0];
	shl.b32 	%r1, %r43, 6;
	cvt.u64.u32 	%rd1, %r43;
	mul.wide.u32 	%rd7, %r43, 4;
	add.s64 	%rd8, %rd4, %rd7;
	ld.u32 	%r99, [%rd8];
	shl.b32 	%r3, %r43, 4;
	shl.b32 	%r46, %r43, 9;
	or.b32  	%r5, %r46, 8;
	mov.b32 	%r45, 0;
	mov.u32 	%r6, %r1;
	mov.u32 	%r102, %r45;
	mov.u32 	%r9, %r45;
	bra.uni 	$L__BB1_2;
$L__BB1_5:                              // %for.cond.cleanup4
                                        //   in Loop: Header=BB1_2 Depth=1
	add.s32 	%r86, %r9, %r3;
	mul.wide.u32 	%rd12, %r86, 4;
	add.s64 	%rd13, %rd5, %rd12;
	st.u32 	[%rd13], %r98;
	add.s32 	%r9, %r9, 1;
	add.s32 	%r6, %r6, 4;
	add.s32 	%r5, %r5, 32;
	setp.eq.s32 	%p55, %r9, 16;
	@%p55 bra 	$L__BB1_6;
$L__BB1_2:                              // %for.cond2.preheader
                                        // =>This Loop Header: Depth=1
                                        //     Child Loop BB1_3 Depth 2
	shl.b32 	%r48, %r9, 2;
	add.s32 	%r49, %r48, %r1;
	cvt.u64.u32 	%rd9, %r49;
	add.s64 	%rd2, %rd3, %rd9;
	mov.u32 	%r93, %r6;
	mov.u32 	%r94, %r45;
	mov.u32 	%r97, %r45;
	mov.u32 	%r98, %r45;
	bra.uni 	$L__BB1_3;
$L__BB1_4:                              // %for.body5.if.end79_crit_edge
                                        //   in Loop: Header=BB1_3 Depth=2
	shl.b32 	%r100, %r97, 3;
	mov.b32 	%r101, 0;
	mov.u32 	%r99, %r15;
$L__BB1_56:                             // %if.end79
                                        //   in Loop: Header=BB1_3 Depth=2
	add.s32 	%r93, %r93, 1;
	shl.b32 	%r85, %r101, %r100;
	or.b32  	%r98, %r85, %r98;
	add.s32 	%r97, %r97, 1;
	add.s32 	%r94, %r94, 8;
	setp.eq.s32 	%p54, %r94, 32;
	@%p54 bra 	$L__BB1_5;
$L__BB1_3:                              // %for.body5
                                        //   Parent Loop BB1_2 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	mov.u32 	%r15, %r99;
	setp.lt.u32 	%p2, %r93, %r42;
	@%p2 bra 	$L__BB1_8;
	bra.uni 	$L__BB1_4;
$L__BB1_8:                              // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	ld.u32 	%r52, [%rd2];
	shr.u32 	%r20, %r52, %r94;
	and.b32  	%r21, %r20, 255;
	mov.b32 	%r51, 5;
	setp.gt.s32 	%p3, %r15, 3;
	@%p3 bra 	$L__BB1_16;
// %bb.9:                               // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.gt.s32 	%p9, %r15, 1;
	@%p9 bra 	$L__BB1_13;
// %bb.10:                              // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p12, %r15, 0;
	@%p12 bra 	$L__BB1_23;
// %bb.11:                              // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p13, %r15, 1;
	@%p13 bra 	$L__BB1_29;
	bra.uni 	$L__BB1_12;
$L__BB1_29:                             // %sw.bb7.i
                                        //   in Loop: Header=BB1_3 Depth=2
	cvt.u16.u32 	%rs2, %r20;
	and.b16  	%rs1, %rs2, 255;
	setp.gt.s16 	%p22, %rs1, 41;
	@%p22 bra 	$L__BB1_33;
// %bb.30:                              // %sw.bb7.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s16 	%p25, %rs1, 34;
	@%p25 bra 	$L__BB1_36;
// %bb.31:                              // %sw.bb7.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s16 	%p26, %rs1, 39;
	@%p26 bra 	$L__BB1_32;
	bra.uni 	$L__BB1_37;
$L__BB1_32:                             // %if.then18.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.b32 	%r99, 7;
	bra.uni 	$L__BB1_40;
$L__BB1_16:                             // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.gt.s32 	%p4, %r15, 5;
	@%p4 bra 	$L__BB1_20;
// %bb.17:                              // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p7, %r15, 4;
	@%p7 bra 	$L__BB1_39;
// %bb.18:                              // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p8, %r15, 5;
	@%p8 bra 	$L__BB1_19;
	bra.uni 	$L__BB1_12;
$L__BB1_19:                             // %sw.bb32.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p16, %r21, 34;
	selp.b32 	%r54, 0, 5, %p16;
	setp.eq.s32 	%p17, %r21, 92;
	selp.b32 	%r99, 6, %r54, %p17;
	bra.uni 	$L__BB1_40;
$L__BB1_13:                             // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p10, %r15, 2;
	@%p10 bra 	$L__BB1_38;
// %bb.14:                              // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p11, %r15, 3;
	@%p11 bra 	$L__BB1_15;
	bra.uni 	$L__BB1_12;
$L__BB1_15:                             // %sw.bb22.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p20, %r21, 42;
	selp.b32 	%r99, 4, 3, %p20;
	bra.uni 	$L__BB1_40;
$L__BB1_20:                             // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p5, %r15, 6;
	mov.u32 	%r99, %r51;
	@%p5 bra 	$L__BB1_40;
// %bb.21:                              // %if.then9
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p6, %r15, 7;
	@%p6 bra 	$L__BB1_22;
	bra.uni 	$L__BB1_12;
$L__BB1_22:                             // %sw.bb40.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p14, %r21, 39;
	selp.b32 	%r53, 0, 7, %p14;
	setp.eq.s32 	%p15, %r21, 92;
	selp.b32 	%r99, 8, %r53, %p15;
	bra.uni 	$L__BB1_40;
$L__BB1_23:                             // %sw.bb.i
                                        //   in Loop: Header=BB1_3 Depth=2
	cvt.u16.u32 	%rs4, %r20;
	and.b16  	%rs3, %rs4, 255;
	mov.b32 	%r99, 1;
	setp.eq.s16 	%p27, %rs3, 47;
	@%p27 bra 	$L__BB1_40;
// %bb.24:                              // %sw.bb.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s16 	%p28, %rs3, 39;
	@%p28 bra 	$L__BB1_27;
// %bb.25:                              // %sw.bb.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.ne.s16 	%p29, %rs3, 34;
	@%p29 bra 	$L__BB1_28;
// %bb.26:                              // %if.then2.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.u32 	%r99, %r51;
	bra.uni 	$L__BB1_40;
$L__BB1_39:                             // %sw.bb25.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p18, %r21, 42;
	selp.b32 	%r55, 4, 3, %p18;
	setp.eq.s32 	%p19, %r21, 47;
	selp.b32 	%r99, 0, %r55, %p19;
	bra.uni 	$L__BB1_40;
$L__BB1_38:                             // %sw.bb20.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p21, %r21, 10;
	selp.b32 	%r99, 0, 2, %p21;
	bra.uni 	$L__BB1_40;
$L__BB1_12:                             // %sw.default.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.b32 	%r99, 7;
	bra.uni 	$L__BB1_40;
$L__BB1_33:                             // %sw.bb7.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.b32 	%r99, 2;
	setp.eq.s16 	%p23, %rs1, 47;
	@%p23 bra 	$L__BB1_40;
// %bb.34:                              // %sw.bb7.i
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.ne.s16 	%p24, %rs1, 42;
	@%p24 bra 	$L__BB1_37;
// %bb.35:                              // %if.then12.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.b32 	%r99, 3;
	bra.uni 	$L__BB1_40;
$L__BB1_27:                             // %if.then5.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.b32 	%r99, 7;
	bra.uni 	$L__BB1_40;
$L__BB1_28:                             // %if.end6.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.b32 	%r99, 0;
	bra.uni 	$L__BB1_40;
$L__BB1_37:                             // %if.end19.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.b32 	%r99, 0;
	bra.uni 	$L__BB1_40;
$L__BB1_36:                             // %if.then15.i
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.u32 	%r99, %r51;
$L__BB1_40:                             // %step_dfa.exit
                                        //   in Loop: Header=BB1_3 Depth=2
	add.s32 	%r66, %r15, -2;
	setp.gt.u32 	%p30, %r66, 2;
	@%p30 bra 	$L__BB1_42;
// %bb.41:                              // %if.then15
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p53, %r21, 10;
	selp.b32 	%r101, 10, 32, %p53;
	mov.u32 	%r100, %r94;
	bra.uni 	$L__BB1_56;
$L__BB1_42:                             // %if.else
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p31, %r15, 1;
	and.b32  	%r69, %r99, 14;
	setp.eq.s32 	%p32, %r69, 2;
	and.pred  	%p33, %p31, %p32;
	mov.b32 	%r67, 32;
	mov.u32 	%r100, %r94;
	mov.u32 	%r101, %r67;
	@%p33 bra 	$L__BB1_56;
// %bb.43:                              // %if.else22
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.gt.u32 	%p34, %r15, 1;
	setp.ne.s32 	%p35, %r21, 47;
	or.pred  	%p36, %p34, %p35;
	@%p36 bra 	$L__BB1_48;
// %bb.44:                              // %if.then28
                                        //   in Loop: Header=BB1_3 Depth=2
	add.s32 	%r29, %r93, 1;
	setp.ge.u32 	%p50, %r29, %r42;
	mov.b32 	%r77, 47;
	mov.u32 	%r100, %r94;
	mov.u32 	%r101, %r77;
	@%p50 bra 	$L__BB1_56;
// %bb.45:                              // %if.then31
                                        //   in Loop: Header=BB1_3 Depth=2
	and.b32  	%r79, %r29, -4;
	cvt.u64.u32 	%rd10, %r79;
	add.s64 	%rd11, %rd3, %rd10;
	ld.u32 	%r80, [%rd11];
	add.s32 	%r81, %r5, %r94;
	and.b32  	%r82, %r81, 24;
	shr.u32 	%r83, %r80, %r82;
	cvt.u16.u32 	%rs8, %r83;
	and.b16  	%rs7, %rs8, 255;
	setp.eq.s16 	%p51, %rs7, 42;
	mov.u32 	%r100, %r94;
	mov.u32 	%r101, %r67;
	@%p51 bra 	$L__BB1_56;
// %bb.46:                              // %if.then31
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s16 	%p52, %rs7, 47;
	mov.u32 	%r100, %r94;
	mov.u32 	%r101, %r67;
	@%p52 bra 	$L__BB1_56;
// %bb.47:                              // %if.then31.if.end79_crit_edge
                                        //   in Loop: Header=BB1_3 Depth=2
	mov.u32 	%r100, %r94;
	mov.u32 	%r101, %r77;
	bra.uni 	$L__BB1_56;
$L__BB1_48:                             // %if.else40
                                        //   in Loop: Header=BB1_3 Depth=2
	add.s32 	%r70, %r15, -5;
	setp.gt.u32 	%p37, %r70, 1;
	@%p37 bra 	$L__BB1_50;
// %bb.49:                              // %if.then44
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p48, %r15, 5;
	setp.eq.s32 	%p49, %r99, 0;
	selp.b32 	%r76, 34, 32, %p48;
	selp.b32 	%r101, %r76, 32, %p49;
	mov.u32 	%r100, %r94;
	bra.uni 	$L__BB1_56;
$L__BB1_50:                             // %if.else48
                                        //   in Loop: Header=BB1_3 Depth=2
	add.s32 	%r71, %r15, -7;
	setp.gt.u32 	%p38, %r71, 1;
	@%p38 bra 	$L__BB1_52;
// %bb.51:                              // %if.then52
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p46, %r15, 7;
	setp.eq.s32 	%p47, %r99, 0;
	selp.b32 	%r75, 39, 32, %p46;
	selp.b32 	%r101, %r75, 32, %p47;
	mov.u32 	%r100, %r94;
	bra.uni 	$L__BB1_56;
$L__BB1_52:                             // %if.else58
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s32 	%p39, %r15, 0;
	setp.eq.s32 	%p41, %r99, 0;
	and.pred  	%p42, %p31, %p41;
	or.pred  	%p43, %p39, %p42;
	mov.u32 	%r100, %r94;
	mov.u32 	%r101, %r21;
	@!%p43 bra 	$L__BB1_56;
	bra.uni 	$L__BB1_53;
$L__BB1_53:                             // %if.then64
                                        //   in Loop: Header=BB1_3 Depth=2
	cvt.u16.u32 	%rs6, %r20;
	and.b16  	%rs5, %rs6, 255;
	setp.eq.s16 	%p44, %rs5, 123;
	@%p44 bra 	$L__BB1_57;
// %bb.54:                              // %if.then64
                                        //   in Loop: Header=BB1_3 Depth=2
	setp.eq.s16 	%p45, %rs5, 125;
	mov.u32 	%r100, %r94;
	mov.u32 	%r101, %r21;
	@%p45 bra 	$L__BB1_55;
	bra.uni 	$L__BB1_56;
$L__BB1_55:                             // %if.then70
                                        //   in Loop: Header=BB1_3 Depth=2
	add.s32 	%r102, %r102, -1;
	mov.b32 	%r101, 125;
	mov.u32 	%r100, %r94;
	bra.uni 	$L__BB1_56;
$L__BB1_57:                             // %if.then66
                                        //   in Loop: Header=BB1_3 Depth=2
	add.s32 	%r102, %r102, 1;
	mov.b32 	%r101, 123;
	mov.u32 	%r100, %r94;
	bra.uni 	$L__BB1_56;
$L__BB1_6:                              // %for.cond.cleanup
	shl.b64 	%rd14, %rd1, 2;
	add.s64 	%rd15, %rd6, %rd14;
	st.u32 	[%rd15], %r102;
$L__BB1_7:                              // %return
	ret;
                                        // -- End function
}
	// .globl	kern_sha256_pages       // -- Begin function kern_sha256_pages
.visible .func kern_sha256_pages(
	.param .b64 kern_sha256_pages_param_0,
	.param .b32 kern_sha256_pages_param_1,
	.param .b32 kern_sha256_pages_param_2,
	.param .b64 kern_sha256_pages_param_3,
	.param .b32 kern_sha256_pages_param_4
)                                       // @kern_sha256_pages
{
	.local .align 4 .b8 	__local_depot2[256];
	.reg .b64 	%SP;
	.reg .b64 	%SPL;
	.reg .pred 	%p<19>;
	.reg .b32 	%r<171>;
	.reg .b64 	%rd<56>;

// %bb.0:                               // %entry
	mov.u64 	%SPL, __local_depot2;
	ld.param.u32 	%r57, [kern_sha256_pages_param_4];
	ld.param.u32 	%r58, [kern_sha256_pages_param_2];
	setp.ge.u32 	%p1, %r57, %r58;
	@%p1 bra 	$L__BB2_23;
// %bb.1:                               // %if.end
	ld.param.u32 	%r56, [kern_sha256_pages_param_1];
	shl.b32 	%r1, %r57, 12;
	setp.le.u32 	%p2, %r56, %r1;
	@%p2 bra 	$L__BB2_23;
// %bb.2:                               // %if.end3
	ld.param.u64 	%rd21, [kern_sha256_pages_param_3];
	ld.param.u64 	%rd20, [kern_sha256_pages_param_0];
	add.u64 	%rd1, %SPL, 0;
	sub.s32 	%r68, %r56, %r1;
	min.u32 	%r2, %r68, 4096;
	shl.b32 	%r3, %r2, 3;
	add.s32 	%r69, %r2, 72;
	shr.u32 	%r4, %r69, 6;
	and.b32  	%r5, %r3, 248;
	cvt.u64.u32 	%rd24, %r68;
	min.u64 	%rd52, %rd24, 4096;
	cvt.u64.u32 	%rd51, %r1;
	mov.b32 	%r156, 0;
	mov.b32 	%r155, 1541459225;
	mov.b32 	%r154, 528734635;
	mov.b32 	%r153, -1694144372;
	mov.b32 	%r152, 1359893119;
	mov.b32 	%r151, -1521486534;
	mov.b32 	%r150, 1013904242;
	mov.b32 	%r149, -1150833019;
	mov.b32 	%r148, 1779033703;
	mov.u64 	%rd23, 0;
	mov.u64 	%rd50, %rd23;
$L__BB2_3:                              // %for.body
                                        // =>This Loop Header: Depth=1
                                        //     Child Loop BB2_4 Depth 2
                                        //     Child Loop BB2_18 Depth 2
                                        //     Child Loop BB2_20 Depth 2
	shl.b32 	%r71, %r156, 6;
	add.s32 	%r156, %r156, 1;
	or.b32  	%r16, %r71, 60;
	add.s64 	%rd7, %rd52, 4294967293;
	add.s64 	%rd8, %rd52, 4294967294;
	add.s64 	%rd9, %rd52, 4294967295;
	mov.b32 	%r157, 488;
	setp.ne.s32 	%p12, %r156, %r4;
	mov.u64 	%rd53, %rd23;
	bra.uni 	$L__BB2_4;
$L__BB2_15:                             // %if.then22.3
                                        //   in Loop: Header=BB2_4 Depth=2
	and.b64  	%rd36, %rd49, 4294967295;
	add.s64 	%rd37, %rd20, %rd36;
	ld.u8 	%r161, [%rd37+3];
$L__BB2_16:                             // %if.end38.3
                                        //   in Loop: Header=BB2_4 Depth=2
	shl.b32 	%r80, %r158, 16;
	or.b32  	%r25, %r159, %r80;
	add.s32 	%r30, %r25, %r160;
	shl.b32 	%r93, %r30, 8;
	or.b32  	%r94, %r161, %r93;
	add.s64 	%rd38, %rd1, %rd53;
	st.local.u32 	[%rd38], %r94;
	add.s64 	%rd53, %rd53, 4;
	cvt.u32.u64 	%r95, %rd53;
	add.s32 	%r157, %r157, -32;
	setp.eq.s32 	%p15, %r95, 64;
	@%p15 bra 	$L__BB2_17;
$L__BB2_4:                              // %for.cond14.preheader
                                        //   Parent Loop BB2_3 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	add.s64 	%rd11, %rd50, %rd53;
	cvt.u32.u64 	%r72, %rd11;
	setp.lt.u32 	%p3, %r72, %r2;
	cvt.u32.u64 	%r147, %rd53;
	add.s64 	%rd49, %rd51, %rd53;
	@%p3 bra 	$L__BB2_5;
	bra.uni 	$L__BB2_6;
$L__BB2_5:                              // %if.then22
                                        //   in Loop: Header=BB2_4 Depth=2
	and.b64  	%rd27, %rd49, 4294967295;
	add.s64 	%rd28, %rd20, %rd27;
	ld.u8 	%r158, [%rd28];
	bra.uni 	$L__BB2_7;
$L__BB2_6:                              // %if.else
                                        //   in Loop: Header=BB2_4 Depth=2
	cvt.u32.u64 	%r74, %rd52;
	setp.eq.s32 	%p4, %r74, %r147;
	selp.b32 	%r158, 128, 0, %p4;
$L__BB2_7:                              // %if.end38
                                        //   in Loop: Header=BB2_4 Depth=2
	add.s32 	%r76, %r72, 1;
	setp.lt.u32 	%p5, %r76, %r2;
	@%p5 bra 	$L__BB2_9;
	bra.uni 	$L__BB2_8;
$L__BB2_9:                              // %if.then22.1
                                        //   in Loop: Header=BB2_4 Depth=2
	and.b64  	%rd30, %rd49, 4294967295;
	add.s64 	%rd31, %rd20, %rd30;
	ld.u8 	%r79, [%rd31+1];
	shl.b32 	%r159, %r79, 8;
	bra.uni 	$L__BB2_10;
$L__BB2_8:                              // %if.else.1
                                        //   in Loop: Header=BB2_4 Depth=2
	cvt.u32.u64 	%r78, %rd9;
	setp.eq.s32 	%p6, %r78, %r147;
	selp.b32 	%r159, 32768, 0, %p6;
$L__BB2_10:                             // %if.end38.1
                                        //   in Loop: Header=BB2_4 Depth=2
	add.s32 	%r26, %r72, 2;
	setp.lt.u32 	%p7, %r26, %r2;
	@%p7 bra 	$L__BB2_12;
	bra.uni 	$L__BB2_11;
$L__BB2_12:                             // %if.then22.2
                                        //   in Loop: Header=BB2_4 Depth=2
	and.b64  	%rd33, %rd49, 4294967295;
	add.s64 	%rd34, %rd20, %rd33;
	ld.u8 	%r160, [%rd34+2];
	bra.uni 	$L__BB2_13;
$L__BB2_11:                             // %if.else.2
                                        //   in Loop: Header=BB2_4 Depth=2
	cvt.u32.u64 	%r83, %rd8;
	setp.eq.s32 	%p9, %r83, %r147;
	setp.lt.u32 	%p10, %r26, %r16;
	shr.u32 	%r84, %r3, %r157;
	and.b32  	%r85, %r84, 255;
	selp.b32 	%r86, 0, %r85, %p10;
	selp.b32 	%r87, 0, %r86, %p12;
	selp.b32 	%r160, 128, %r87, %p9;
$L__BB2_13:                             // %if.end38.2
                                        //   in Loop: Header=BB2_4 Depth=2
	add.s32 	%r31, %r72, 3;
	setp.lt.u32 	%p11, %r31, %r2;
	@%p11 bra 	$L__BB2_15;
// %bb.14:                              // %if.else.3
                                        //   in Loop: Header=BB2_4 Depth=2
	cvt.u32.u64 	%r90, %rd7;
	setp.eq.s32 	%p13, %r90, %r147;
	setp.lt.u32 	%p14, %r31, %r16;
	selp.b32 	%r91, 0, %r5, %p14;
	selp.b32 	%r92, 0, %r91, %p12;
	selp.b32 	%r161, 128, %r92, %p13;
	bra.uni 	$L__BB2_16;
$L__BB2_17:                             // %for.body46.preheader
                                        //   in Loop: Header=BB2_3 Depth=1
	ld.local.u32 	%r162, [%rd1];
	mov.u64 	%rd54, 0;
$L__BB2_18:                             // %for.body46
                                        //   Parent Loop BB2_3 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	add.s64 	%rd40, %rd1, %rd54;
	ld.local.u32 	%r37, [%rd40+4];
	shf.l.wrap.b32 	%r96, %r37, %r37, 25;
	shf.l.wrap.b32 	%r97, %r37, %r37, 14;
	xor.b32  	%r98, %r96, %r97;
	shr.u32 	%r99, %r37, 3;
	xor.b32  	%r100, %r98, %r99;
	ld.local.u32 	%r101, [%rd40+56];
	shf.l.wrap.b32 	%r102, %r101, %r101, 15;
	shf.l.wrap.b32 	%r103, %r101, %r101, 13;
	xor.b32  	%r104, %r102, %r103;
	shr.u32 	%r105, %r101, 10;
	xor.b32  	%r106, %r104, %r105;
	ld.local.u32 	%r107, [%rd40+36];
	add.s32 	%r108, %r107, %r162;
	add.s32 	%r109, %r108, %r100;
	add.s32 	%r110, %r109, %r106;
	st.local.u32 	[%rd40+64], %r110;
	add.s64 	%rd54, %rd54, 4;
	cvt.u32.u64 	%r111, %rd54;
	setp.ne.s32 	%p16, %r111, 192;
	mov.u32 	%r162, %r37;
	@%p16 bra 	$L__BB2_18;
// %bb.19:                              // %for.body93.preheader
                                        //   in Loop: Header=BB2_3 Depth=1
	mov.u64 	%rd55, 0;
	mov.u32 	%r163, %r155;
	mov.u32 	%r164, %r154;
	mov.u32 	%r165, %r153;
	mov.u32 	%r166, %r152;
	mov.u32 	%r167, %r151;
	mov.u32 	%r168, %r150;
	mov.u32 	%r169, %r149;
	mov.u32 	%r170, %r148;
$L__BB2_20:                             // %for.body93
                                        //   Parent Loop BB2_3 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	mov.u32 	%r53, %r170;
	mov.u32 	%r52, %r169;
	mov.u32 	%r51, %r168;
	mov.u32 	%r49, %r166;
	mov.u32 	%r48, %r165;
	mov.u32 	%r47, %r164;
	shf.l.wrap.b32 	%r112, %r49, %r49, 26;
	shf.l.wrap.b32 	%r113, %r49, %r49, 21;
	xor.b32  	%r114, %r112, %r113;
	shf.l.wrap.b32 	%r115, %r49, %r49, 7;
	xor.b32  	%r116, %r114, %r115;
	and.b32  	%r117, %r49, %r48;
	not.b32 	%r118, %r49;
	and.b32  	%r119, %r47, %r118;
	or.b32  	%r120, %r119, %r117;
	mov.u64 	%rd42, SHA256_K;
	add.s64 	%rd43, %rd42, %rd55;
	ld.global.nc.u32 	%r121, [%rd43];
	add.s64 	%rd44, %rd1, %rd55;
	ld.local.u32 	%r122, [%rd44];
	add.s32 	%r123, %r120, %r163;
	add.s32 	%r124, %r123, %r116;
	add.s32 	%r125, %r124, %r121;
	add.s32 	%r126, %r125, %r122;
	shf.l.wrap.b32 	%r127, %r53, %r53, 30;
	shf.l.wrap.b32 	%r128, %r53, %r53, 19;
	xor.b32  	%r129, %r127, %r128;
	shf.l.wrap.b32 	%r130, %r53, %r53, 10;
	xor.b32  	%r131, %r129, %r130;
	xor.b32  	%r132, %r52, %r51;
	and.b32  	%r133, %r132, %r53;
	and.b32  	%r134, %r52, %r51;
	xor.b32  	%r135, %r133, %r134;
	add.s32 	%r136, %r131, %r135;
	add.s32 	%r166, %r126, %r167;
	add.s32 	%r170, %r136, %r126;
	add.s64 	%rd55, %rd55, 4;
	cvt.u32.u64 	%r137, %rd55;
	setp.eq.s32 	%p17, %r137, 256;
	mov.u32 	%r163, %r47;
	mov.u32 	%r164, %r48;
	mov.u32 	%r165, %r49;
	mov.u32 	%r167, %r51;
	mov.u32 	%r168, %r52;
	mov.u32 	%r169, %r53;
	@%p17 bra 	$L__BB2_21;
	bra.uni 	$L__BB2_20;
$L__BB2_21:                             // %for.cond.cleanup92
                                        //   in Loop: Header=BB2_3 Depth=1
	add.s32 	%r148, %r170, %r148;
	add.s32 	%r149, %r53, %r149;
	add.s32 	%r150, %r52, %r150;
	add.s32 	%r151, %r51, %r151;
	add.s32 	%r152, %r166, %r152;
	add.s32 	%r153, %r49, %r153;
	add.s32 	%r154, %r48, %r154;
	add.s32 	%r155, %r47, %r155;
	add.s64 	%rd52, %rd52, -64;
	add.s64 	%rd51, %rd51, 64;
	add.s64 	%rd50, %rd50, 64;
	@%p12 bra 	$L__BB2_3;
// %bb.22:                              // %for.cond.cleanup
	shl.b32 	%r138, %r57, 3;
	prmt.b32 	%r139, %r148, 0, 291;
	mul.wide.u32 	%rd45, %r138, 4;
	add.s64 	%rd46, %rd21, %rd45;
	st.u32 	[%rd46], %r139;
	prmt.b32 	%r140, %r149, 0, 291;
	st.u32 	[%rd46+4], %r140;
	prmt.b32 	%r141, %r150, 0, 291;
	st.u32 	[%rd46+8], %r141;
	prmt.b32 	%r142, %r151, 0, 291;
	st.u32 	[%rd46+12], %r142;
	prmt.b32 	%r143, %r152, 0, 291;
	st.u32 	[%rd46+16], %r143;
	prmt.b32 	%r144, %r153, 0, 291;
	st.u32 	[%rd46+20], %r144;
	prmt.b32 	%r145, %r154, 0, 291;
	st.u32 	[%rd46+24], %r145;
	prmt.b32 	%r146, %r155, 0, 291;
	st.u32 	[%rd46+28], %r146;
$L__BB2_23:                             // %cleanup.cont
	ret;
                                        // -- End function
}
	// .globl	kern_aarch64_encode     // -- Begin function kern_aarch64_encode
.visible .func kern_aarch64_encode(
	.param .b64 kern_aarch64_encode_param_0,
	.param .b32 kern_aarch64_encode_param_1,
	.param .b64 kern_aarch64_encode_param_2,
	.param .b32 kern_aarch64_encode_param_3
)                                       // @kern_aarch64_encode
{
	.reg .pred 	%p<100>;
	.reg .b32 	%r<283>;
	.reg .b64 	%rd<7>;

// %bb.0:                               // %entry
	ld.param.u32 	%r73, [kern_aarch64_encode_param_3];
	ld.param.u32 	%r74, [kern_aarch64_encode_param_1];
	setp.ge.u32 	%p1, %r73, %r74;
	@%p1 bra 	$L__BB3_167;
// %bb.1:                               // %if.end
	ld.param.u64 	%rd2, [kern_aarch64_encode_param_2];
	ld.param.u64 	%rd1, [kern_aarch64_encode_param_0];
	shl.b32 	%r77, %r73, 2;
	mul.wide.u32 	%rd3, %r77, 4;
	add.s64 	%rd4, %rd1, %rd3;
	ld.u32 	%r76, [%rd4];
	ld.u32 	%r1, [%rd4+4];
	ld.u32 	%r2, [%rd4+8];
	and.b32  	%r4, %r1, 31;
	bfe.u32 	%r5, %r1, 8, 5;
	bfe.u32 	%r6, %r1, 16, 5;
	mov.b32 	%r282, -721215457;
	setp.gt.s32 	%p2, %r76, 33;
	@%p2 bra 	$L__BB3_66;
	bra.uni 	$L__BB3_2;
$L__BB3_66:                             // %if.end
	setp.gt.s32 	%p3, %r76, 50;
	@%p3 bra 	$L__BB3_99;
// %bb.67:                              // %if.end
	setp.gt.s32 	%p28, %r76, 41;
	@%p28 bra 	$L__BB3_83;
	bra.uni 	$L__BB3_68;
$L__BB3_83:                             // %if.end
	setp.gt.s32 	%p29, %r76, 45;
	@%p29 bra 	$L__BB3_91;
	bra.uni 	$L__BB3_84;
$L__BB3_91:                             // %if.end
	setp.gt.s32 	%p30, %r76, 47;
	@%p30 bra 	$L__BB3_95;
	bra.uni 	$L__BB3_92;
$L__BB3_95:                             // %if.end
	setp.eq.s32 	%p31, %r76, 48;
	@%p31 bra 	$L__BB3_155;
// %bb.96:                              // %if.end
	setp.eq.s32 	%p32, %r76, 49;
	@%p32 bra 	$L__BB3_156;
// %bb.97:                              // %if.end
	setp.eq.s32 	%p33, %r76, 50;
	@%p33 bra 	$L__BB3_98;
	bra.uni 	$L__BB3_166;
$L__BB3_98:                             // %sw.bb269
	shl.b32 	%r118, %r2, 10;
	and.b32  	%r119, %r118, 4193280;
	or.b32  	%r120, %r4, %r119;
	or.b32  	%r282, %r120, -1862269984;
	bra.uni 	$L__BB3_166;
$L__BB3_2:                              // %if.end
	setp.gt.s32 	%p52, %r76, 16;
	@%p52 bra 	$L__BB3_34;
	bra.uni 	$L__BB3_3;
$L__BB3_34:                             // %if.end
	setp.gt.s32 	%p53, %r76, 24;
	@%p53 bra 	$L__BB3_50;
	bra.uni 	$L__BB3_35;
$L__BB3_50:                             // %if.end
	setp.gt.s32 	%p54, %r76, 28;
	@%p54 bra 	$L__BB3_58;
	bra.uni 	$L__BB3_51;
$L__BB3_58:                             // %if.end
	setp.gt.s32 	%p55, %r76, 30;
	@%p55 bra 	$L__BB3_62;
	bra.uni 	$L__BB3_59;
$L__BB3_62:                             // %if.end
	setp.eq.s32 	%p56, %r76, 31;
	@%p56 bra 	$L__BB3_146;
// %bb.63:                              // %if.end
	setp.eq.s32 	%p57, %r76, 32;
	@%p57 bra 	$L__BB3_147;
// %bb.64:                              // %if.end
	setp.eq.s32 	%p58, %r76, 33;
	@%p58 bra 	$L__BB3_65;
	bra.uni 	$L__BB3_166;
$L__BB3_65:                             // %sw.bb192
	shl.b32 	%r160, %r2, 7;
	and.b32  	%r161, %r160, 4193280;
	or.b32  	%r162, %r4, %r161;
	or.b32  	%r282, %r162, -113245216;
	bra.uni 	$L__BB3_166;
$L__BB3_99:                             // %if.end
	setp.gt.s32 	%p4, %r76, 58;
	@%p4 bra 	$L__BB3_115;
	bra.uni 	$L__BB3_100;
$L__BB3_115:                            // %if.end
	setp.gt.s32 	%p5, %r76, 62;
	@%p5 bra 	$L__BB3_123;
	bra.uni 	$L__BB3_116;
$L__BB3_123:                            // %if.end
	setp.gt.s32 	%p6, %r76, 64;
	@%p6 bra 	$L__BB3_127;
	bra.uni 	$L__BB3_124;
$L__BB3_127:                            // %if.end
	setp.eq.s32 	%p7, %r76, 65;
	@%p7 bra 	$L__BB3_164;
// %bb.128:                             // %if.end
	setp.eq.s32 	%p8, %r76, 66;
	@%p8 bra 	$L__BB3_165;
// %bb.129:                             // %if.end
	setp.eq.s32 	%p9, %r76, 67;
	@%p9 bra 	$L__BB3_130;
	bra.uni 	$L__BB3_166;
$L__BB3_130:                            // %sw.bb346
	shl.b32 	%r280, %r5, 16;
	or.b32  	%r281, %r280, %r4;
	or.b32  	%r282, %r281, -1442839584;
	bra.uni 	$L__BB3_166;
$L__BB3_3:                              // %if.end
	ld.u32 	%r3, [%rd4+12];
	setp.gt.s32 	%p77, %r76, 8;
	@%p77 bra 	$L__BB3_19;
// %bb.4:                               // %if.end
	setp.gt.s32 	%p89, %r76, 4;
	@%p89 bra 	$L__BB3_12;
// %bb.5:                               // %if.end
	setp.gt.s32 	%p95, %r76, 2;
	@%p95 bra 	$L__BB3_9;
// %bb.6:                               // %if.end
	setp.eq.s32 	%p98, %r76, 1;
	@%p98 bra 	$L__BB3_131;
// %bb.7:                               // %if.end
	setp.eq.s32 	%p99, %r76, 2;
	@%p99 bra 	$L__BB3_8;
	bra.uni 	$L__BB3_166;
$L__BB3_8:                              // %sw.bb22
	shr.s32 	%r268, %r2, 31;
	shr.u32 	%r269, %r268, 29;
	add.s32 	%r270, %r2, %r269;
	shl.b32 	%r271, %r270, 12;
	and.b32  	%r272, %r271, 4161536;
	or.b32  	%r282, %r272, -1463780355;
	bra.uni 	$L__BB3_166;
$L__BB3_35:                             // %if.end
	setp.gt.s32 	%p66, %r76, 20;
	@%p66 bra 	$L__BB3_43;
// %bb.36:                              // %if.end
	setp.gt.s32 	%p72, %r76, 18;
	@%p72 bra 	$L__BB3_40;
// %bb.37:                              // %if.end
	setp.eq.s32 	%p75, %r76, 17;
	@%p75 bra 	$L__BB3_139;
// %bb.38:                              // %if.end
	setp.eq.s32 	%p76, %r76, 18;
	@%p76 bra 	$L__BB3_39;
	bra.uni 	$L__BB3_166;
$L__BB3_39:                             // %sw.bb116
	shl.b32 	%r205, %r6, 16;
	shl.b32 	%r206, %r5, 5;
	or.b32  	%r207, %r205, %r206;
	or.b32  	%r208, %r207, %r4;
	or.b32  	%r282, %r208, -1698684928;
	bra.uni 	$L__BB3_166;
$L__BB3_68:                             // %if.end
	setp.gt.s32 	%p41, %r76, 37;
	@%p41 bra 	$L__BB3_76;
// %bb.69:                              // %if.end
	setp.gt.s32 	%p47, %r76, 35;
	@%p47 bra 	$L__BB3_73;
// %bb.70:                              // %if.end
	setp.eq.s32 	%p50, %r76, 34;
	@%p50 bra 	$L__BB3_148;
// %bb.71:                              // %if.end
	setp.eq.s32 	%p51, %r76, 35;
	@%p51 bra 	$L__BB3_72;
	bra.uni 	$L__BB3_166;
$L__BB3_72:                             // %sw.bb202
	shl.b32 	%r156, %r5, 5;
	or.b32  	%r157, %r156, %r4;
	or.b32  	%r282, %r157, -117440512;
	bra.uni 	$L__BB3_166;
$L__BB3_100:                            // %if.end
	setp.gt.s32 	%p17, %r76, 54;
	@%p17 bra 	$L__BB3_108;
// %bb.101:                             // %if.end
	setp.gt.s32 	%p23, %r76, 52;
	@%p23 bra 	$L__BB3_105;
// %bb.102:                             // %if.end
	setp.eq.s32 	%p26, %r76, 51;
	@%p26 bra 	$L__BB3_157;
// %bb.103:                             // %if.end
	setp.eq.s32 	%p27, %r76, 52;
	@%p27 bra 	$L__BB3_104;
	bra.uni 	$L__BB3_166;
$L__BB3_104:                            // %sw.bb277
	shl.b32 	%r115, %r5, 5;
	or.b32  	%r116, %r115, %r4;
	or.b32  	%r282, %r116, -1637416960;
	bra.uni 	$L__BB3_166;
$L__BB3_19:                             // %if.end
	setp.gt.s32 	%p78, %r76, 12;
	@%p78 bra 	$L__BB3_27;
// %bb.20:                              // %if.end
	setp.gt.s32 	%p84, %r76, 10;
	@%p84 bra 	$L__BB3_24;
// %bb.21:                              // %if.end
	setp.eq.s32 	%p87, %r76, 9;
	@%p87 bra 	$L__BB3_135;
// %bb.22:                              // %if.end
	setp.eq.s32 	%p88, %r76, 10;
	@%p88 bra 	$L__BB3_23;
	bra.uni 	$L__BB3_166;
$L__BB3_23:                             // %sw.bb65
	shl.b32 	%r240, %r6, 16;
	shl.b32 	%r241, %r5, 5;
	or.b32  	%r242, %r240, %r241;
	or.b32  	%r243, %r242, %r4;
	or.b32  	%r282, %r243, -1962934272;
	bra.uni 	$L__BB3_166;
$L__BB3_51:                             // %if.end
	setp.gt.s32 	%p61, %r76, 26;
	@%p61 bra 	$L__BB3_55;
// %bb.52:                              // %if.end
	setp.eq.s32 	%p64, %r76, 25;
	@%p64 bra 	$L__BB3_143;
// %bb.53:                              // %if.end
	setp.eq.s32 	%p65, %r76, 26;
	@%p65 bra 	$L__BB3_54;
	bra.uni 	$L__BB3_166;
$L__BB3_54:                             // %sw.bb155
	shl.b32 	%r182, %r2, 5;
	and.b32  	%r183, %r182, 16777184;
	or.b32  	%r184, %r4, %r183;
	or.b32  	%r282, %r184, -1258291200;
	bra.uni 	$L__BB3_166;
$L__BB3_84:                             // %if.end
	setp.gt.s32 	%p36, %r76, 43;
	@%p36 bra 	$L__BB3_88;
// %bb.85:                              // %if.end
	setp.eq.s32 	%p39, %r76, 42;
	@%p39 bra 	$L__BB3_152;
// %bb.86:                              // %if.end
	setp.eq.s32 	%p40, %r76, 43;
	@%p40 bra 	$L__BB3_87;
	bra.uni 	$L__BB3_166;
$L__BB3_87:                             // %sw.bb238
	shl.b32 	%r136, %r5, 5;
	or.b32  	%r137, %r136, %r4;
	or.b32  	%r282, %r137, 2038431744;
	bra.uni 	$L__BB3_166;
$L__BB3_116:                            // %if.end
	setp.gt.s32 	%p12, %r76, 60;
	@%p12 bra 	$L__BB3_120;
// %bb.117:                             // %if.end
	setp.eq.s32 	%p15, %r76, 59;
	@%p15 bra 	$L__BB3_161;
// %bb.118:                             // %if.end
	setp.eq.s32 	%p16, %r76, 60;
	@%p16 bra 	$L__BB3_119;
	bra.uni 	$L__BB3_166;
$L__BB3_119:                            // %sw.bb309
	shl.b32 	%r99, %r5, 5;
	or.b32  	%r100, %r99, %r4;
	or.b32  	%r282, %r100, -1636302848;
	bra.uni 	$L__BB3_166;
$L__BB3_43:                             // %if.end
	setp.gt.s32 	%p67, %r76, 22;
	@%p67 bra 	$L__BB3_47;
// %bb.44:                              // %if.end
	setp.eq.s32 	%p70, %r76, 21;
	@%p70 bra 	$L__BB3_141;
// %bb.45:                              // %if.end
	setp.eq.s32 	%p71, %r76, 22;
	@%p71 bra 	$L__BB3_46;
	bra.uni 	$L__BB3_166;
$L__BB3_46:                             // %sw.bb137
	shl.b32 	%r192, %r2, 12;
	and.b32  	%r193, %r192, 2093056;
	or.b32  	%r194, %r4, %r193;
	or.b32  	%r282, %r194, -134216800;
	bra.uni 	$L__BB3_166;
$L__BB3_76:                             // %if.end
	setp.gt.s32 	%p42, %r76, 39;
	@%p42 bra 	$L__BB3_80;
// %bb.77:                              // %if.end
	setp.eq.s32 	%p45, %r76, 38;
	@%p45 bra 	$L__BB3_150;
// %bb.78:                              // %if.end
	setp.eq.s32 	%p46, %r76, 39;
	@%p46 bra 	$L__BB3_79;
	bra.uni 	$L__BB3_166;
$L__BB3_79:                             // %sw.bb218
	shl.b32 	%r146, %r6, 16;
	shl.b32 	%r147, %r5, 5;
	or.b32  	%r148, %r146, %r147;
	or.b32  	%r149, %r148, %r4;
	or.b32  	%r282, %r149, -1698691072;
	bra.uni 	$L__BB3_166;
$L__BB3_108:                            // %if.end
	setp.gt.s32 	%p18, %r76, 56;
	@%p18 bra 	$L__BB3_112;
// %bb.109:                             // %if.end
	setp.eq.s32 	%p21, %r76, 55;
	@%p21 bra 	$L__BB3_159;
// %bb.110:                             // %if.end
	setp.eq.s32 	%p22, %r76, 56;
	@%p22 bra 	$L__BB3_111;
	bra.uni 	$L__BB3_166;
$L__BB3_111:                            // %sw.bb293
	shl.b32 	%r107, %r5, 5;
	or.b32  	%r108, %r107, %r4;
	or.b32  	%r282, %r108, 505593856;
	bra.uni 	$L__BB3_166;
$L__BB3_12:                             // %if.end
	setp.gt.s32 	%p90, %r76, 6;
	@%p90 bra 	$L__BB3_16;
// %bb.13:                              // %if.end
	setp.eq.s32 	%p93, %r76, 5;
	@%p93 bra 	$L__BB3_133;
// %bb.14:                              // %if.end
	setp.eq.s32 	%p94, %r76, 6;
	@%p94 bra 	$L__BB3_15;
	bra.uni 	$L__BB3_166;
$L__BB3_15:                             // %sw.bb40
	mov.b32 	%r282, -698416192;
	bra.uni 	$L__BB3_166;
$L__BB3_27:                             // %if.end
	setp.gt.s32 	%p79, %r76, 14;
	@%p79 bra 	$L__BB3_31;
// %bb.28:                              // %if.end
	setp.eq.s32 	%p82, %r76, 13;
	@%p82 bra 	$L__BB3_137;
// %bb.29:                              // %if.end
	setp.eq.s32 	%p83, %r76, 14;
	@%p83 bra 	$L__BB3_30;
	bra.uni 	$L__BB3_166;
$L__BB3_30:                             // %sw.bb89
	shl.b32 	%r221, %r6, 16;
	shl.b32 	%r222, %r3, 10;
	and.b32  	%r223, %r222, 31744;
	or.b32  	%r224, %r223, %r221;
	shl.b32 	%r225, %r5, 5;
	or.b32  	%r226, %r224, %r225;
	or.b32  	%r227, %r226, %r4;
	or.b32  	%r282, %r227, -1694466048;
	bra.uni 	$L__BB3_166;
$L__BB3_55:                             // %if.end
	setp.eq.s32 	%p62, %r76, 27;
	@%p62 bra 	$L__BB3_144;
// %bb.56:                              // %if.end
	setp.eq.s32 	%p63, %r76, 28;
	@%p63 bra 	$L__BB3_57;
	bra.uni 	$L__BB3_166;
$L__BB3_57:                             // %sw.bb163
	or.b32  	%r282, %r4, -1879048192;
	bra.uni 	$L__BB3_166;
$L__BB3_88:                             // %if.end
	setp.eq.s32 	%p37, %r76, 44;
	@%p37 bra 	$L__BB3_153;
// %bb.89:                              // %if.end
	setp.eq.s32 	%p38, %r76, 45;
	@%p38 bra 	$L__BB3_90;
	bra.uni 	$L__BB3_166;
$L__BB3_90:                             // %sw.bb246
	shl.b32 	%r132, %r5, 5;
	or.b32  	%r133, %r132, %r4;
	or.b32  	%r282, %r133, 2030043136;
	bra.uni 	$L__BB3_166;
$L__BB3_120:                            // %if.end
	setp.eq.s32 	%p13, %r76, 61;
	@%p13 bra 	$L__BB3_162;
// %bb.121:                             // %if.end
	setp.eq.s32 	%p14, %r76, 62;
	@%p14 bra 	$L__BB3_122;
	bra.uni 	$L__BB3_166;
$L__BB3_122:                            // %sw.bb319
	shl.b32 	%r91, %r6, 16;
	shl.b32 	%r92, %r5, 5;
	or.b32  	%r93, %r91, %r92;
	or.b32  	%r94, %r93, %r4;
	or.b32  	%r282, %r94, 509622272;
	bra.uni 	$L__BB3_166;
$L__BB3_40:                             // %if.end
	setp.eq.s32 	%p73, %r76, 19;
	@%p73 bra 	$L__BB3_140;
// %bb.41:                              // %if.end
	setp.eq.s32 	%p74, %r76, 20;
	@%p74 bra 	$L__BB3_42;
	bra.uni 	$L__BB3_166;
$L__BB3_42:                             // %sw.bb128
	shl.b32 	%r198, %r6, 16;
	shl.b32 	%r199, %r5, 5;
	or.b32  	%r200, %r198, %r199;
	or.b32  	%r282, %r200, -352321505;
	bra.uni 	$L__BB3_166;
$L__BB3_47:                             // %if.end
	setp.eq.s32 	%p68, %r76, 23;
	@%p68 bra 	$L__BB3_142;
// %bb.48:                              // %if.end
	setp.eq.s32 	%p69, %r76, 24;
	@%p69 bra 	$L__BB3_49;
	bra.uni 	$L__BB3_166;
$L__BB3_49:                             // %sw.bb147
	and.b32  	%r188, %r2, 67108863;
	or.b32  	%r282, %r188, 335544320;
	bra.uni 	$L__BB3_166;
$L__BB3_73:                             // %if.end
	setp.eq.s32 	%p48, %r76, 36;
	@%p48 bra 	$L__BB3_149;
// %bb.74:                              // %if.end
	setp.eq.s32 	%p49, %r76, 37;
	@%p49 bra 	$L__BB3_75;
	bra.uni 	$L__BB3_166;
$L__BB3_75:                             // %sw.bb210
	shl.b32 	%r152, %r5, 5;
	or.b32  	%r153, %r152, %r4;
	or.b32  	%r282, %r153, 956301312;
	bra.uni 	$L__BB3_166;
$L__BB3_105:                            // %if.end
	setp.eq.s32 	%p24, %r76, 53;
	@%p24 bra 	$L__BB3_158;
// %bb.106:                             // %if.end
	setp.eq.s32 	%p25, %r76, 54;
	@%p25 bra 	$L__BB3_107;
	bra.uni 	$L__BB3_166;
$L__BB3_107:                            // %sw.bb285
	shl.b32 	%r111, %r5, 5;
	or.b32  	%r112, %r111, %r4;
	or.b32  	%r282, %r112, 505872384;
	bra.uni 	$L__BB3_166;
$L__BB3_80:                             // %if.end
	setp.eq.s32 	%p43, %r76, 40;
	@%p43 bra 	$L__BB3_151;
// %bb.81:                              // %if.end
	setp.eq.s32 	%p44, %r76, 41;
	@%p44 bra 	$L__BB3_82;
	bra.uni 	$L__BB3_166;
$L__BB3_82:                             // %sw.bb230
	shl.b32 	%r140, %r5, 16;
	or.b32  	%r141, %r140, %r4;
	or.b32  	%r282, %r141, 704644064;
	bra.uni 	$L__BB3_166;
$L__BB3_112:                            // %if.end
	setp.eq.s32 	%p19, %r76, 57;
	@%p19 bra 	$L__BB3_160;
// %bb.113:                             // %if.end
	setp.eq.s32 	%p20, %r76, 58;
	@%p20 bra 	$L__BB3_114;
	bra.uni 	$L__BB3_166;
$L__BB3_114:                            // %sw.bb301
	shl.b32 	%r103, %r5, 5;
	or.b32  	%r104, %r103, %r4;
	or.b32  	%r282, %r104, -1637744640;
	bra.uni 	$L__BB3_166;
$L__BB3_59:                             // %if.end
	setp.eq.s32 	%p59, %r76, 29;
	@%p59 bra 	$L__BB3_145;
// %bb.60:                              // %if.end
	setp.eq.s32 	%p60, %r76, 30;
	@%p60 bra 	$L__BB3_61;
	bra.uni 	$L__BB3_166;
$L__BB3_61:                             // %sw.bb172
	shl.b32 	%r171, %r2, 10;
	and.b32  	%r172, %r171, 4193280;
	shl.b32 	%r173, %r5, 5;
	or.b32  	%r174, %r172, %r173;
	or.b32  	%r175, %r174, %r4;
	or.b32  	%r282, %r175, -113246208;
	bra.uni 	$L__BB3_166;
$L__BB3_9:                              // %if.end
	setp.eq.s32 	%p96, %r76, 3;
	@%p96 bra 	$L__BB3_132;
// %bb.10:                              // %if.end
	setp.eq.s32 	%p97, %r76, 4;
	@%p97 bra 	$L__BB3_11;
	bra.uni 	$L__BB3_166;
$L__BB3_11:                             // %sw.bb32
	shl.b32 	%r265, %r2, 10;
	and.b32  	%r266, %r265, 4193280;
	or.b32  	%r282, %r266, -788528129;
	bra.uni 	$L__BB3_166;
$L__BB3_24:                             // %if.end
	setp.eq.s32 	%p85, %r76, 11;
	@%p85 bra 	$L__BB3_136;
// %bb.25:                              // %if.end
	setp.eq.s32 	%p86, %r76, 12;
	@%p86 bra 	$L__BB3_26;
	bra.uni 	$L__BB3_166;
$L__BB3_26:                             // %sw.bb77
	shl.b32 	%r232, %r6, 16;
	shl.b32 	%r233, %r5, 5;
	or.b32  	%r234, %r232, %r233;
	or.b32  	%r235, %r234, %r4;
	or.b32  	%r282, %r235, -1694467072;
	bra.uni 	$L__BB3_166;
$L__BB3_16:                             // %if.end
	setp.eq.s32 	%p91, %r76, 7;
	@%p91 bra 	$L__BB3_134;
// %bb.17:                              // %if.end
	setp.eq.s32 	%p92, %r76, 8;
	@%p92 bra 	$L__BB3_18;
	bra.uni 	$L__BB3_166;
$L__BB3_18:                             // %sw.bb49
	shl.b32 	%r250, %r3, 21;
	and.b32  	%r251, %r250, 6291456;
	shl.b32 	%r252, %r2, 5;
	and.b32  	%r253, %r252, 2097120;
	or.b32  	%r254, %r253, %r251;
	or.b32  	%r255, %r254, %r4;
	or.b32  	%r282, %r255, -226492416;
	bra.uni 	$L__BB3_166;
$L__BB3_31:                             // %if.end
	setp.eq.s32 	%p80, %r76, 15;
	@%p80 bra 	$L__BB3_138;
// %bb.32:                              // %if.end
	setp.eq.s32 	%p81, %r76, 16;
	@%p81 bra 	$L__BB3_33;
	bra.uni 	$L__BB3_166;
$L__BB3_33:                             // %sw.bb104
	shl.b32 	%r213, %r6, 16;
	shl.b32 	%r214, %r5, 5;
	or.b32  	%r215, %r213, %r214;
	or.b32  	%r216, %r215, %r4;
	or.b32  	%r282, %r216, -1442840576;
	bra.uni 	$L__BB3_166;
$L__BB3_92:                             // %if.end
	setp.eq.s32 	%p34, %r76, 46;
	@%p34 bra 	$L__BB3_154;
// %bb.93:                              // %if.end
	setp.eq.s32 	%p35, %r76, 47;
	@%p35 bra 	$L__BB3_94;
	bra.uni 	$L__BB3_166;
$L__BB3_94:                             // %sw.bb254
	shl.b32 	%r128, %r5, 5;
	or.b32  	%r129, %r128, %r4;
	or.b32  	%r282, %r129, -1186988032;
	bra.uni 	$L__BB3_166;
$L__BB3_124:                            // %if.end
	setp.eq.s32 	%p10, %r76, 63;
	@%p10 bra 	$L__BB3_163;
// %bb.125:                             // %if.end
	setp.eq.s32 	%p11, %r76, 64;
	@%p11 bra 	$L__BB3_126;
	bra.uni 	$L__BB3_166;
$L__BB3_126:                            // %sw.bb331
	shl.b32 	%r83, %r6, 16;
	shl.b32 	%r84, %r5, 5;
	or.b32  	%r85, %r83, %r84;
	or.b32  	%r86, %r85, %r4;
	or.b32  	%r282, %r86, 509614080;
	bra.uni 	$L__BB3_166;
$L__BB3_147:                            // %sw.bb186
	shl.b32 	%r163, %r2, 7;
	and.b32  	%r164, %r163, 4193280;
	or.b32  	%r165, %r4, %r164;
	or.b32  	%r282, %r165, -117439520;
	bra.uni 	$L__BB3_166;
$L__BB3_156:                            // %sw.bb262
	shl.b32 	%r121, %r2, 10;
	and.b32  	%r122, %r121, 4193280;
	shl.b32 	%r123, %r5, 5;
	or.b32  	%r124, %r122, %r123;
	or.b32  	%r125, %r124, %r4;
	or.b32  	%r282, %r125, -1182793728;
	bra.uni 	$L__BB3_166;
$L__BB3_165:                            // %sw.bb342
	shl.b32 	%r78, %r5, 5;
	or.b32  	%r79, %r78, %r4;
	or.b32  	%r282, %r79, 509689856;
	bra.uni 	$L__BB3_166;
$L__BB3_146:                            // %sw.bb179
	shl.b32 	%r166, %r2, 10;
	and.b32  	%r167, %r166, 4193280;
	shl.b32 	%r168, %r5, 5;
	or.b32  	%r169, %r167, %r168;
	or.b32  	%r170, %r169, %r4;
	or.b32  	%r282, %r170, -1862270976;
	bra.uni 	$L__BB3_166;
$L__BB3_143:                            // %sw.bb150
	shl.b32 	%r185, %r2, 5;
	and.b32  	%r186, %r185, 16777184;
	or.b32  	%r187, %r4, %r186;
	or.b32  	%r282, %r187, -1275068416;
	bra.uni 	$L__BB3_166;
$L__BB3_144:                            // %sw.bb160
	and.b32  	%r181, %r2, 67108863;
	or.b32  	%r282, %r181, -1811939328;
	bra.uni 	$L__BB3_166;
$L__BB3_155:                            // %sw.bb258
	shl.b32 	%r126, %r5, 5;
	or.b32  	%r127, %r126, %r4;
	or.b32  	%r282, %r127, -1191182336;
	bra.uni 	$L__BB3_166;
$L__BB3_164:                            // %sw.bb337
	shl.b32 	%r80, %r6, 16;
	shl.b32 	%r81, %r5, 5;
	or.b32  	%r82, %r80, %r81;
	or.b32  	%r282, %r82, 509616128;
	bra.uni 	$L__BB3_166;
$L__BB3_152:                            // %sw.bb234
	shl.b32 	%r138, %r5, 5;
	or.b32  	%r139, %r138, %r4;
	or.b32  	%r282, %r139, 960495616;
	bra.uni 	$L__BB3_166;
$L__BB3_161:                            // %sw.bb305
	shl.b32 	%r101, %r5, 5;
	or.b32  	%r102, %r101, %r4;
	or.b32  	%r282, %r102, -1637679104;
	bra.uni 	$L__BB3_166;
$L__BB3_153:                            // %sw.bb242
	shl.b32 	%r134, %r5, 5;
	or.b32  	%r135, %r134, %r4;
	or.b32  	%r282, %r135, 2034237440;
	bra.uni 	$L__BB3_166;
$L__BB3_162:                            // %sw.bb313
	shl.b32 	%r95, %r6, 16;
	shl.b32 	%r96, %r5, 5;
	or.b32  	%r97, %r95, %r96;
	or.b32  	%r98, %r97, %r4;
	or.b32  	%r282, %r98, 509618176;
	bra.uni 	$L__BB3_166;
$L__BB3_139:                            // %sw.bb110
	shl.b32 	%r209, %r6, 16;
	shl.b32 	%r210, %r5, 5;
	or.b32  	%r211, %r209, %r210;
	or.b32  	%r212, %r211, %r4;
	or.b32  	%r282, %r212, -905969664;
	bra.uni 	$L__BB3_166;
$L__BB3_141:                            // %sw.bb133
	shr.u32 	%r195, %r1, 12;
	and.b32  	%r196, %r195, 61440;
	or.b32  	%r197, %r196, %r4;
	xor.b32  	%r282, %r197, -1700849696;
	bra.uni 	$L__BB3_166;
$L__BB3_140:                            // %sw.bb122
	shl.b32 	%r201, %r6, 16;
	shl.b32 	%r202, %r5, 5;
	or.b32  	%r203, %r201, %r202;
	or.b32  	%r204, %r203, %r4;
	or.b32  	%r282, %r204, -1698682880;
	bra.uni 	$L__BB3_166;
$L__BB3_142:                            // %sw.bb142
	shl.b32 	%r189, %r2, 12;
	and.b32  	%r190, %r189, 2093056;
	or.b32  	%r191, %r4, %r190;
	or.b32  	%r282, %r191, -130022496;
	bra.uni 	$L__BB3_166;
$L__BB3_148:                            // %sw.bb198
	shl.b32 	%r158, %r5, 5;
	or.b32  	%r159, %r158, %r4;
	or.b32  	%r282, %r159, -113246208;
	bra.uni 	$L__BB3_166;
$L__BB3_157:                            // %sw.bb274
	shl.b32 	%r117, %r5, 5;
	or.b32  	%r282, %r117, -700514304;
	bra.uni 	$L__BB3_166;
$L__BB3_150:                            // %sw.bb214
	shl.b32 	%r150, %r5, 5;
	or.b32  	%r151, %r150, %r4;
	or.b32  	%r282, %r151, -1824490496;
	bra.uni 	$L__BB3_166;
$L__BB3_159:                            // %sw.bb289
	shl.b32 	%r109, %r5, 5;
	or.b32  	%r110, %r109, %r4;
	or.b32  	%r282, %r110, 505806848;
	bra.uni 	$L__BB3_166;
$L__BB3_149:                            // %sw.bb206
	shl.b32 	%r154, %r5, 5;
	or.b32  	%r155, %r154, %r4;
	or.b32  	%r282, %r155, 964689920;
	bra.uni 	$L__BB3_166;
$L__BB3_158:                            // %sw.bb281
	shl.b32 	%r113, %r5, 5;
	or.b32  	%r114, %r113, %r4;
	or.b32  	%r282, %r114, -1637482496;
	bra.uni 	$L__BB3_166;
$L__BB3_151:                            // %sw.bb224
	shl.b32 	%r142, %r6, 16;
	shl.b32 	%r143, %r5, 5;
	or.b32  	%r144, %r142, %r143;
	or.b32  	%r145, %r144, %r4;
	or.b32  	%r282, %r145, -1698683904;
	bra.uni 	$L__BB3_166;
$L__BB3_160:                            // %sw.bb297
	shl.b32 	%r105, %r5, 5;
	or.b32  	%r106, %r105, %r4;
	or.b32  	%r282, %r106, 509755392;
	bra.uni 	$L__BB3_166;
$L__BB3_145:                            // %sw.bb165
	shl.b32 	%r176, %r2, 10;
	and.b32  	%r177, %r176, 4193280;
	shl.b32 	%r178, %r5, 5;
	or.b32  	%r179, %r177, %r178;
	or.b32  	%r180, %r179, %r4;
	or.b32  	%r282, %r180, -1862270976;
	bra.uni 	$L__BB3_166;
$L__BB3_131:                            // %sw.bb17
	shr.s32 	%r273, %r2, 31;
	shr.u32 	%r274, %r273, 29;
	add.s32 	%r275, %r2, %r274;
	shr.u32 	%r276, %r275, 3;
	neg.s32 	%r277, %r276;
	shl.b32 	%r278, %r277, 15;
	and.b32  	%r279, %r278, 4161536;
	or.b32  	%r282, %r279, -1451197443;
	bra.uni 	$L__BB3_166;
$L__BB3_135:                            // %sw.bb57
	shl.b32 	%r244, %r3, 21;
	and.b32  	%r245, %r244, 6291456;
	shl.b32 	%r246, %r2, 5;
	and.b32  	%r247, %r246, 2097120;
	or.b32  	%r248, %r247, %r245;
	or.b32  	%r249, %r248, %r4;
	or.b32  	%r282, %r249, -1837105152;
	bra.uni 	$L__BB3_166;
$L__BB3_133:                            // %sw.bb36
	shl.b32 	%r263, %r2, 10;
	and.b32  	%r264, %r263, 4193280;
	or.b32  	%r282, %r264, -1862269953;
	bra.uni 	$L__BB3_166;
$L__BB3_137:                            // %sw.bb83
	shl.b32 	%r228, %r6, 16;
	shl.b32 	%r229, %r5, 5;
	or.b32  	%r230, %r228, %r229;
	or.b32  	%r231, %r230, %r4;
	or.b32  	%r282, %r231, -1698690048;
	bra.uni 	$L__BB3_166;
$L__BB3_132:                            // %sw.bb31
	mov.b32 	%r282, -1862269955;
	bra.uni 	$L__BB3_166;
$L__BB3_136:                            // %sw.bb71
	shl.b32 	%r236, %r6, 16;
	shl.b32 	%r237, %r5, 5;
	or.b32  	%r238, %r236, %r237;
	or.b32  	%r239, %r238, %r4;
	or.b32  	%r282, %r239, -889192448;
	bra.uni 	$L__BB3_166;
$L__BB3_134:                            // %sw.bb41
	shl.b32 	%r256, %r3, 21;
	and.b32  	%r257, %r256, 6291456;
	shl.b32 	%r258, %r2, 5;
	and.b32  	%r259, %r258, 2097120;
	or.b32  	%r260, %r259, %r257;
	or.b32  	%r261, %r260, %r4;
	or.b32  	%r282, %r261, -763363328;
	bra.uni 	$L__BB3_166;
$L__BB3_138:                            // %sw.bb98
	shl.b32 	%r217, %r6, 16;
	shl.b32 	%r218, %r5, 5;
	or.b32  	%r219, %r217, %r218;
	or.b32  	%r220, %r219, %r4;
	or.b32  	%r282, %r220, -1979711488;
	bra.uni 	$L__BB3_166;
$L__BB3_154:                            // %sw.bb250
	shl.b32 	%r130, %r5, 5;
	or.b32  	%r131, %r130, %r4;
	or.b32  	%r282, %r131, -1182793728;
	bra.uni 	$L__BB3_166;
$L__BB3_163:                            // %sw.bb325
	shl.b32 	%r87, %r6, 16;
	shl.b32 	%r88, %r5, 5;
	or.b32  	%r89, %r87, %r88;
	or.b32  	%r90, %r89, %r4;
	or.b32  	%r282, %r90, 509609984;
$L__BB3_166:                            // %sw.epilog
	mul.wide.u32 	%rd5, %r73, 4;
	add.s64 	%rd6, %rd2, %rd5;
	st.u32 	[%rd6], %r282;
$L__BB3_167:                            // %return
	ret;
                                        // -- End function
}
	// .globl	gpu_dfa_monoid          // -- Begin function gpu_dfa_monoid
.visible .entry gpu_dfa_monoid(
	.param .u64 gpu_dfa_monoid_param_0,
	.param .u32 gpu_dfa_monoid_param_1,
	.param .u32 gpu_dfa_monoid_param_2,
	.param .u64 gpu_dfa_monoid_param_3
)                                       // @gpu_dfa_monoid
{
	.reg .pred 	%p<181>;
	.reg .b16 	%rs<20>;
	.reg .b32 	%r<181>;
	.reg .b64 	%rd<9>;

// %bb.0:
	ld.param.u32 	%r35, [gpu_dfa_monoid_param_2];
	mov.u32 	%r36, %tid.x;
	mov.u32 	%r37, %ctaid.x;
	mov.u32 	%r38, %ntid.x;
	mad.lo.s32 	%r1, %r37, %r38, %r36;
	setp.ge.u32 	%p1, %r1, %r35;
	@%p1 bra 	$L__BB4_36;
// %bb.1:                               // %if.end.i
	ld.param.u32 	%r34, [gpu_dfa_monoid_param_1];
	ld.param.u64 	%rd4, [gpu_dfa_monoid_param_3];
	cvta.to.global.u64 	%rd1, %rd4;
	shl.b32 	%r171, %r1, 6;
	add.s32 	%r41, %r171, 64;
	min.u32 	%r3, %r41, %r34;
	setp.ge.u32 	%p2, %r171, %r3;
	mov.b32 	%r169, 1985229328;
	mov.b32 	%r172, 8;
	@%p2 bra 	$L__BB4_35;
// %bb.2:                               // %for.body.i.preheader
	ld.param.u64 	%rd3, [gpu_dfa_monoid_param_0];
	cvta.to.global.u64 	%rd2, %rd3;
	shl.b32 	%r168, %r1, 9;
	mov.b32 	%r172, 8;
	mov.b32 	%r169, 1985229328;
	bra.uni 	$L__BB4_3;
$L__BB4_33:                             // %sw.default.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r172, 7;
$L__BB4_34:                             // %step_dfa.exit.i
                                        //   in Loop: Header=BB4_3 Depth=1
	or.b32  	%r169, %r31, %r154;
	add.s32 	%r171, %r171, 1;
	add.s32 	%r168, %r168, 8;
	setp.eq.s32 	%p180, %r3, %r171;
	@%p180 bra 	$L__BB4_35;
$L__BB4_3:                              // %for.body.i
                                        // =>This Inner Loop Header: Depth=1
	mov.u32 	%r9, %r172;
	and.b32  	%r46, %r171, -4;
	cvt.u64.u32 	%rd5, %r46;
	add.s64 	%rd6, %rd2, %rd5;
	ld.global.u32 	%r47, [%rd6];
	and.b32  	%r48, %r168, 24;
	shr.u32 	%r49, %r47, %r48;
	and.b32  	%r50, %r49, 255;
	setp.eq.s32 	%p3, %r50, 39;
	selp.b32 	%r51, 0, 7, %p3;
	setp.eq.s32 	%p4, %r50, 92;
	selp.b32 	%r11, 8, %r51, %p4;
	setp.eq.s32 	%p5, %r50, 34;
	selp.b32 	%r52, 0, 5, %p5;
	selp.b32 	%r12, 6, %r52, %p4;
	setp.eq.s32 	%p6, %r50, 42;
	selp.b32 	%r13, 4, 3, %p6;
	setp.eq.s32 	%p7, %r50, 47;
	selp.b32 	%r14, 0, %r13, %p7;
	setp.eq.s32 	%p8, %r50, 10;
	selp.b32 	%r172, 0, 2, %p8;
	cvt.u16.u32 	%rs1, %r49;
	and.b32  	%r45, %r169, 15;
	mov.b32 	%r44, 5;
	setp.gt.s32 	%p9, %r45, 3;
	@%p9 bra 	$L__BB4_12;
// %bb.4:                               // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p15, %r45, 1;
	@%p15 bra 	$L__BB4_10;
// %bb.5:                               // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p18, %r45, 0;
	@%p18 bra 	$L__BB4_37;
// %bb.6:                               // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p19, %r45, 1;
	@%p19 bra 	$L__BB4_7;
	bra.uni 	$L__BB4_17;
$L__BB4_7:                              // %sw.bb7.i60.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs2, %rs1, 255;
	setp.gt.s16 	%p20, %rs2, 41;
	@%p20 bra 	$L__BB4_45;
// %bb.8:                               // %sw.bb7.i60.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p23, %rs2, 34;
	@%p23 bra 	$L__BB4_9;
// %bb.43:                              // %sw.bb7.i60.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p24, %rs2, 39;
	@%p24 bra 	$L__BB4_44;
	bra.uni 	$L__BB4_48;
$L__BB4_44:                             // %if.then18.i61.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r173, 7;
	bra.uni 	$L__BB4_49;
$L__BB4_12:                             // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p10, %r45, 5;
	@%p10 bra 	$L__BB4_15;
// %bb.13:                              // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p13, %r45, 4;
	mov.u32 	%r173, %r14;
	@%p13 bra 	$L__BB4_49;
// %bb.14:                              // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p14, %r45, 5;
	mov.u32 	%r173, %r12;
	@%p14 bra 	$L__BB4_49;
	bra.uni 	$L__BB4_17;
$L__BB4_10:                             // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p16, %r45, 2;
	mov.u32 	%r173, %r172;
	@%p16 bra 	$L__BB4_49;
// %bb.11:                              // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p17, %r45, 3;
	mov.u32 	%r173, %r13;
	@%p17 bra 	$L__BB4_49;
	bra.uni 	$L__BB4_17;
$L__BB4_15:                             // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p11, %r45, 6;
	mov.u32 	%r173, %r44;
	@%p11 bra 	$L__BB4_49;
// %bb.16:                              // %for.body.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p12, %r45, 7;
	mov.u32 	%r173, %r11;
	@%p12 bra 	$L__BB4_49;
$L__BB4_17:                             // %sw.default.i69.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r173, 7;
	bra.uni 	$L__BB4_49;
$L__BB4_37:                             // %sw.bb.i65.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs3, %rs1, 255;
	mov.b32 	%r173, 1;
	setp.eq.s16 	%p25, %rs3, 47;
	@%p25 bra 	$L__BB4_49;
// %bb.38:                              // %sw.bb.i65.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p26, %rs3, 39;
	@%p26 bra 	$L__BB4_41;
// %bb.39:                              // %sw.bb.i65.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p27, %rs3, 34;
	@%p27 bra 	$L__BB4_42;
// %bb.40:                              // %if.then2.i67.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r173, %r44;
	bra.uni 	$L__BB4_49;
$L__BB4_45:                             // %sw.bb7.i60.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r173, 2;
	setp.eq.s16 	%p21, %rs2, 47;
	@%p21 bra 	$L__BB4_49;
// %bb.46:                              // %sw.bb7.i60.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p22, %rs2, 42;
	@%p22 bra 	$L__BB4_48;
// %bb.47:                              // %if.then12.i63.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r173, 3;
	bra.uni 	$L__BB4_49;
$L__BB4_41:                             // %if.then5.i66.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r173, 7;
	bra.uni 	$L__BB4_49;
$L__BB4_42:                             // %if.end6.i68.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r173, 0;
	bra.uni 	$L__BB4_49;
$L__BB4_48:                             // %if.end19.i64.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r173, 0;
	bra.uni 	$L__BB4_49;
$L__BB4_9:                              // %if.then15.i62.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r173, %r44;
$L__BB4_49:                             // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	bfe.u32 	%r64, %r169, 4, 4;
	setp.gt.s32 	%p28, %r64, 3;
	@%p28 bra 	$L__BB4_58;
// %bb.50:                              // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p34, %r64, 1;
	@%p34 bra 	$L__BB4_56;
// %bb.51:                              // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p37, %r64, 0;
	@%p37 bra 	$L__BB4_70;
// %bb.52:                              // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p38, %r64, 1;
	@%p38 bra 	$L__BB4_53;
	bra.uni 	$L__BB4_63;
$L__BB4_53:                             // %sw.bb7.i60.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs4, %rs1, 255;
	setp.gt.s16 	%p39, %rs4, 41;
	@%p39 bra 	$L__BB4_66;
// %bb.54:                              // %sw.bb7.i60.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p42, %rs4, 34;
	@%p42 bra 	$L__BB4_55;
// %bb.64:                              // %sw.bb7.i60.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p43, %rs4, 39;
	@%p43 bra 	$L__BB4_65;
	bra.uni 	$L__BB4_68;
$L__BB4_65:                             // %if.then18.i61.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 7;
	bra.uni 	$L__BB4_76;
$L__BB4_58:                             // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p29, %r64, 5;
	@%p29 bra 	$L__BB4_61;
// %bb.59:                              // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p32, %r64, 4;
	mov.u32 	%r174, %r14;
	@%p32 bra 	$L__BB4_76;
// %bb.60:                              // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p33, %r64, 5;
	mov.u32 	%r174, %r12;
	@%p33 bra 	$L__BB4_76;
	bra.uni 	$L__BB4_63;
$L__BB4_56:                             // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p35, %r64, 2;
	mov.u32 	%r174, %r172;
	@%p35 bra 	$L__BB4_76;
// %bb.57:                              // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p36, %r64, 3;
	mov.u32 	%r174, %r13;
	@%p36 bra 	$L__BB4_76;
	bra.uni 	$L__BB4_63;
$L__BB4_61:                             // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p30, %r64, 6;
	mov.u32 	%r174, %r44;
	@%p30 bra 	$L__BB4_76;
// %bb.62:                              // %step_dfa.exit70.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s32 	%p31, %r64, 7;
	mov.u32 	%r174, %r11;
	@%p31 bra 	$L__BB4_63;
	bra.uni 	$L__BB4_76;
$L__BB4_63:                             // %sw.default.i69.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 7;
	bra.uni 	$L__BB4_76;
$L__BB4_70:                             // %sw.bb.i65.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs5, %rs1, 255;
	setp.eq.s16 	%p44, %rs5, 34;
	@%p44 bra 	$L__BB4_74;
// %bb.71:                              // %sw.bb.i65.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 1;
	setp.eq.s16 	%p45, %rs5, 47;
	@%p45 bra 	$L__BB4_76;
// %bb.72:                              // %sw.bb.i65.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p46, %rs5, 39;
	@%p46 bra 	$L__BB4_75;
// %bb.73:                              // %if.then5.i66.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 7;
	bra.uni 	$L__BB4_76;
$L__BB4_66:                             // %sw.bb7.i60.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p40, %rs4, 42;
	@%p40 bra 	$L__BB4_69;
// %bb.67:                              // %sw.bb7.i60.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 2;
	setp.eq.s16 	%p41, %rs4, 47;
	@%p41 bra 	$L__BB4_76;
$L__BB4_68:                             // %if.end19.i64.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 0;
	bra.uni 	$L__BB4_76;
$L__BB4_74:                             // %if.then2.i67.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r174, %r44;
	bra.uni 	$L__BB4_76;
$L__BB4_75:                             // %if.end6.i68.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 0;
	bra.uni 	$L__BB4_76;
$L__BB4_55:                             // %if.then15.i62.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r174, %r44;
	bra.uni 	$L__BB4_76;
$L__BB4_69:                             // %if.then12.i63.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r174, 3;
$L__BB4_76:                             // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	shl.b32 	%r77, %r174, 4;
	bfe.u32 	%r76, %r169, 8, 4;
	setp.gt.s32 	%p47, %r76, 3;
	@%p47 bra 	$L__BB4_85;
// %bb.77:                              // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p53, %r76, 1;
	@%p53 bra 	$L__BB4_83;
// %bb.78:                              // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p56, %r76, 0;
	@%p56 bra 	$L__BB4_97;
// %bb.79:                              // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p57, %r76, 1;
	@%p57 bra 	$L__BB4_80;
	bra.uni 	$L__BB4_90;
$L__BB4_80:                             // %sw.bb7.i60.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs6, %rs1, 255;
	setp.gt.s16 	%p58, %rs6, 41;
	@%p58 bra 	$L__BB4_93;
// %bb.81:                              // %sw.bb7.i60.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p61, %rs6, 34;
	@%p61 bra 	$L__BB4_82;
// %bb.91:                              // %sw.bb7.i60.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p62, %rs6, 39;
	@%p62 bra 	$L__BB4_92;
	bra.uni 	$L__BB4_95;
$L__BB4_92:                             // %if.then18.i61.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 7;
	bra.uni 	$L__BB4_103;
$L__BB4_85:                             // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p48, %r76, 5;
	@%p48 bra 	$L__BB4_88;
// %bb.86:                              // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p51, %r76, 4;
	mov.u32 	%r175, %r14;
	@%p51 bra 	$L__BB4_103;
// %bb.87:                              // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p52, %r76, 5;
	mov.u32 	%r175, %r12;
	@%p52 bra 	$L__BB4_103;
	bra.uni 	$L__BB4_90;
$L__BB4_83:                             // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p54, %r76, 2;
	mov.u32 	%r175, %r172;
	@%p54 bra 	$L__BB4_103;
// %bb.84:                              // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p55, %r76, 3;
	mov.u32 	%r175, %r13;
	@%p55 bra 	$L__BB4_103;
	bra.uni 	$L__BB4_90;
$L__BB4_88:                             // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p49, %r76, 6;
	mov.u32 	%r175, %r44;
	@%p49 bra 	$L__BB4_103;
// %bb.89:                              // %step_dfa.exit70.1.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s32 	%p50, %r76, 7;
	mov.u32 	%r175, %r11;
	@%p50 bra 	$L__BB4_90;
	bra.uni 	$L__BB4_103;
$L__BB4_90:                             // %sw.default.i69.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 7;
	bra.uni 	$L__BB4_103;
$L__BB4_97:                             // %sw.bb.i65.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs7, %rs1, 255;
	setp.eq.s16 	%p63, %rs7, 34;
	@%p63 bra 	$L__BB4_101;
// %bb.98:                              // %sw.bb.i65.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 1;
	setp.eq.s16 	%p64, %rs7, 47;
	@%p64 bra 	$L__BB4_103;
// %bb.99:                              // %sw.bb.i65.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p65, %rs7, 39;
	@%p65 bra 	$L__BB4_102;
// %bb.100:                             // %if.then5.i66.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 7;
	bra.uni 	$L__BB4_103;
$L__BB4_93:                             // %sw.bb7.i60.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p59, %rs6, 42;
	@%p59 bra 	$L__BB4_96;
// %bb.94:                              // %sw.bb7.i60.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 2;
	setp.eq.s16 	%p60, %rs6, 47;
	@%p60 bra 	$L__BB4_103;
$L__BB4_95:                             // %if.end19.i64.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 0;
	bra.uni 	$L__BB4_103;
$L__BB4_101:                            // %if.then2.i67.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r175, %r44;
	bra.uni 	$L__BB4_103;
$L__BB4_102:                            // %if.end6.i68.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 0;
	bra.uni 	$L__BB4_103;
$L__BB4_82:                             // %if.then15.i62.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r175, %r44;
	bra.uni 	$L__BB4_103;
$L__BB4_96:                             // %if.then12.i63.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r175, 3;
$L__BB4_103:                            // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	or.b32  	%r21, %r77, %r173;
	shl.b32 	%r90, %r175, 8;
	bfe.u32 	%r89, %r169, 12, 4;
	setp.gt.s32 	%p66, %r89, 3;
	@%p66 bra 	$L__BB4_112;
// %bb.104:                             // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p72, %r89, 1;
	@%p72 bra 	$L__BB4_110;
// %bb.105:                             // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p75, %r89, 0;
	@%p75 bra 	$L__BB4_124;
// %bb.106:                             // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p76, %r89, 1;
	@%p76 bra 	$L__BB4_107;
	bra.uni 	$L__BB4_117;
$L__BB4_107:                            // %sw.bb7.i60.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs8, %rs1, 255;
	setp.gt.s16 	%p77, %rs8, 41;
	@%p77 bra 	$L__BB4_120;
// %bb.108:                             // %sw.bb7.i60.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p80, %rs8, 34;
	@%p80 bra 	$L__BB4_109;
// %bb.118:                             // %sw.bb7.i60.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p81, %rs8, 39;
	@%p81 bra 	$L__BB4_119;
	bra.uni 	$L__BB4_122;
$L__BB4_119:                            // %if.then18.i61.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 7;
	bra.uni 	$L__BB4_130;
$L__BB4_112:                            // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p67, %r89, 5;
	@%p67 bra 	$L__BB4_115;
// %bb.113:                             // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p70, %r89, 4;
	mov.u32 	%r176, %r14;
	@%p70 bra 	$L__BB4_130;
// %bb.114:                             // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p71, %r89, 5;
	mov.u32 	%r176, %r12;
	@%p71 bra 	$L__BB4_130;
	bra.uni 	$L__BB4_117;
$L__BB4_110:                            // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p73, %r89, 2;
	mov.u32 	%r176, %r172;
	@%p73 bra 	$L__BB4_130;
// %bb.111:                             // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p74, %r89, 3;
	mov.u32 	%r176, %r13;
	@%p74 bra 	$L__BB4_130;
	bra.uni 	$L__BB4_117;
$L__BB4_115:                            // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p68, %r89, 6;
	mov.u32 	%r176, %r44;
	@%p68 bra 	$L__BB4_130;
// %bb.116:                             // %step_dfa.exit70.2.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s32 	%p69, %r89, 7;
	mov.u32 	%r176, %r11;
	@%p69 bra 	$L__BB4_117;
	bra.uni 	$L__BB4_130;
$L__BB4_117:                            // %sw.default.i69.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 7;
	bra.uni 	$L__BB4_130;
$L__BB4_124:                            // %sw.bb.i65.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs9, %rs1, 255;
	setp.eq.s16 	%p82, %rs9, 34;
	@%p82 bra 	$L__BB4_128;
// %bb.125:                             // %sw.bb.i65.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 1;
	setp.eq.s16 	%p83, %rs9, 47;
	@%p83 bra 	$L__BB4_130;
// %bb.126:                             // %sw.bb.i65.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p84, %rs9, 39;
	@%p84 bra 	$L__BB4_129;
// %bb.127:                             // %if.then5.i66.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 7;
	bra.uni 	$L__BB4_130;
$L__BB4_120:                            // %sw.bb7.i60.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p78, %rs8, 42;
	@%p78 bra 	$L__BB4_123;
// %bb.121:                             // %sw.bb7.i60.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 2;
	setp.eq.s16 	%p79, %rs8, 47;
	@%p79 bra 	$L__BB4_130;
$L__BB4_122:                            // %if.end19.i64.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 0;
	bra.uni 	$L__BB4_130;
$L__BB4_128:                            // %if.then2.i67.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r176, %r44;
	bra.uni 	$L__BB4_130;
$L__BB4_129:                            // %if.end6.i68.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 0;
	bra.uni 	$L__BB4_130;
$L__BB4_109:                            // %if.then15.i62.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r176, %r44;
	bra.uni 	$L__BB4_130;
$L__BB4_123:                            // %if.then12.i63.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r176, 3;
$L__BB4_130:                            // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	or.b32  	%r23, %r21, %r90;
	shl.b32 	%r103, %r176, 12;
	bfe.u32 	%r102, %r169, 16, 4;
	setp.gt.s32 	%p85, %r102, 3;
	@%p85 bra 	$L__BB4_139;
// %bb.131:                             // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p91, %r102, 1;
	@%p91 bra 	$L__BB4_137;
// %bb.132:                             // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p94, %r102, 0;
	@%p94 bra 	$L__BB4_151;
// %bb.133:                             // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p95, %r102, 1;
	@%p95 bra 	$L__BB4_134;
	bra.uni 	$L__BB4_144;
$L__BB4_134:                            // %sw.bb7.i60.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs10, %rs1, 255;
	setp.gt.s16 	%p96, %rs10, 41;
	@%p96 bra 	$L__BB4_147;
// %bb.135:                             // %sw.bb7.i60.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p99, %rs10, 34;
	@%p99 bra 	$L__BB4_136;
// %bb.145:                             // %sw.bb7.i60.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p100, %rs10, 39;
	@%p100 bra 	$L__BB4_146;
	bra.uni 	$L__BB4_149;
$L__BB4_146:                            // %if.then18.i61.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 7;
	bra.uni 	$L__BB4_157;
$L__BB4_139:                            // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p86, %r102, 5;
	@%p86 bra 	$L__BB4_142;
// %bb.140:                             // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p89, %r102, 4;
	mov.u32 	%r177, %r14;
	@%p89 bra 	$L__BB4_157;
// %bb.141:                             // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p90, %r102, 5;
	mov.u32 	%r177, %r12;
	@%p90 bra 	$L__BB4_157;
	bra.uni 	$L__BB4_144;
$L__BB4_137:                            // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p92, %r102, 2;
	mov.u32 	%r177, %r172;
	@%p92 bra 	$L__BB4_157;
// %bb.138:                             // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p93, %r102, 3;
	mov.u32 	%r177, %r13;
	@%p93 bra 	$L__BB4_157;
	bra.uni 	$L__BB4_144;
$L__BB4_142:                            // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p87, %r102, 6;
	mov.u32 	%r177, %r44;
	@%p87 bra 	$L__BB4_157;
// %bb.143:                             // %step_dfa.exit70.3.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s32 	%p88, %r102, 7;
	mov.u32 	%r177, %r11;
	@%p88 bra 	$L__BB4_144;
	bra.uni 	$L__BB4_157;
$L__BB4_144:                            // %sw.default.i69.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 7;
	bra.uni 	$L__BB4_157;
$L__BB4_151:                            // %sw.bb.i65.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs11, %rs1, 255;
	setp.eq.s16 	%p101, %rs11, 34;
	@%p101 bra 	$L__BB4_155;
// %bb.152:                             // %sw.bb.i65.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 1;
	setp.eq.s16 	%p102, %rs11, 47;
	@%p102 bra 	$L__BB4_157;
// %bb.153:                             // %sw.bb.i65.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p103, %rs11, 39;
	@%p103 bra 	$L__BB4_156;
// %bb.154:                             // %if.then5.i66.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 7;
	bra.uni 	$L__BB4_157;
$L__BB4_147:                            // %sw.bb7.i60.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p97, %rs10, 42;
	@%p97 bra 	$L__BB4_150;
// %bb.148:                             // %sw.bb7.i60.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 2;
	setp.eq.s16 	%p98, %rs10, 47;
	@%p98 bra 	$L__BB4_157;
$L__BB4_149:                            // %if.end19.i64.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 0;
	bra.uni 	$L__BB4_157;
$L__BB4_155:                            // %if.then2.i67.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r177, %r44;
	bra.uni 	$L__BB4_157;
$L__BB4_156:                            // %if.end6.i68.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 0;
	bra.uni 	$L__BB4_157;
$L__BB4_136:                            // %if.then15.i62.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r177, %r44;
	bra.uni 	$L__BB4_157;
$L__BB4_150:                            // %if.then12.i63.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r177, 3;
$L__BB4_157:                            // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	or.b32  	%r25, %r23, %r103;
	shl.b32 	%r116, %r177, 16;
	bfe.u32 	%r115, %r169, 20, 4;
	setp.gt.s32 	%p104, %r115, 3;
	@%p104 bra 	$L__BB4_166;
// %bb.158:                             // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p110, %r115, 1;
	@%p110 bra 	$L__BB4_164;
// %bb.159:                             // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p113, %r115, 0;
	@%p113 bra 	$L__BB4_178;
// %bb.160:                             // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p114, %r115, 1;
	@%p114 bra 	$L__BB4_161;
	bra.uni 	$L__BB4_171;
$L__BB4_161:                            // %sw.bb7.i60.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs12, %rs1, 255;
	setp.gt.s16 	%p115, %rs12, 41;
	@%p115 bra 	$L__BB4_174;
// %bb.162:                             // %sw.bb7.i60.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p118, %rs12, 34;
	@%p118 bra 	$L__BB4_163;
// %bb.172:                             // %sw.bb7.i60.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p119, %rs12, 39;
	@%p119 bra 	$L__BB4_173;
	bra.uni 	$L__BB4_176;
$L__BB4_173:                            // %if.then18.i61.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 7;
	bra.uni 	$L__BB4_184;
$L__BB4_166:                            // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p105, %r115, 5;
	@%p105 bra 	$L__BB4_169;
// %bb.167:                             // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p108, %r115, 4;
	mov.u32 	%r178, %r14;
	@%p108 bra 	$L__BB4_184;
// %bb.168:                             // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p109, %r115, 5;
	mov.u32 	%r178, %r12;
	@%p109 bra 	$L__BB4_184;
	bra.uni 	$L__BB4_171;
$L__BB4_164:                            // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p111, %r115, 2;
	mov.u32 	%r178, %r172;
	@%p111 bra 	$L__BB4_184;
// %bb.165:                             // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p112, %r115, 3;
	mov.u32 	%r178, %r13;
	@%p112 bra 	$L__BB4_184;
	bra.uni 	$L__BB4_171;
$L__BB4_169:                            // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p106, %r115, 6;
	mov.u32 	%r178, %r44;
	@%p106 bra 	$L__BB4_184;
// %bb.170:                             // %step_dfa.exit70.4.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s32 	%p107, %r115, 7;
	mov.u32 	%r178, %r11;
	@%p107 bra 	$L__BB4_171;
	bra.uni 	$L__BB4_184;
$L__BB4_171:                            // %sw.default.i69.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 7;
	bra.uni 	$L__BB4_184;
$L__BB4_178:                            // %sw.bb.i65.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs13, %rs1, 255;
	setp.eq.s16 	%p120, %rs13, 34;
	@%p120 bra 	$L__BB4_182;
// %bb.179:                             // %sw.bb.i65.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 1;
	setp.eq.s16 	%p121, %rs13, 47;
	@%p121 bra 	$L__BB4_184;
// %bb.180:                             // %sw.bb.i65.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p122, %rs13, 39;
	@%p122 bra 	$L__BB4_183;
// %bb.181:                             // %if.then5.i66.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 7;
	bra.uni 	$L__BB4_184;
$L__BB4_174:                            // %sw.bb7.i60.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p116, %rs12, 42;
	@%p116 bra 	$L__BB4_177;
// %bb.175:                             // %sw.bb7.i60.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 2;
	setp.eq.s16 	%p117, %rs12, 47;
	@%p117 bra 	$L__BB4_184;
$L__BB4_176:                            // %if.end19.i64.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 0;
	bra.uni 	$L__BB4_184;
$L__BB4_182:                            // %if.then2.i67.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r178, %r44;
	bra.uni 	$L__BB4_184;
$L__BB4_183:                            // %if.end6.i68.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 0;
	bra.uni 	$L__BB4_184;
$L__BB4_163:                            // %if.then15.i62.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r178, %r44;
	bra.uni 	$L__BB4_184;
$L__BB4_177:                            // %if.then12.i63.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r178, 3;
$L__BB4_184:                            // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	or.b32  	%r27, %r25, %r116;
	shl.b32 	%r129, %r178, 20;
	bfe.u32 	%r128, %r169, 24, 4;
	setp.gt.s32 	%p123, %r128, 3;
	@%p123 bra 	$L__BB4_193;
// %bb.185:                             // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p129, %r128, 1;
	@%p129 bra 	$L__BB4_191;
// %bb.186:                             // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p132, %r128, 0;
	@%p132 bra 	$L__BB4_205;
// %bb.187:                             // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p133, %r128, 1;
	@%p133 bra 	$L__BB4_188;
	bra.uni 	$L__BB4_198;
$L__BB4_188:                            // %sw.bb7.i60.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs14, %rs1, 255;
	setp.gt.s16 	%p134, %rs14, 41;
	@%p134 bra 	$L__BB4_201;
// %bb.189:                             // %sw.bb7.i60.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p137, %rs14, 34;
	@%p137 bra 	$L__BB4_190;
// %bb.199:                             // %sw.bb7.i60.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p138, %rs14, 39;
	@%p138 bra 	$L__BB4_200;
	bra.uni 	$L__BB4_203;
$L__BB4_200:                            // %if.then18.i61.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 7;
	bra.uni 	$L__BB4_211;
$L__BB4_193:                            // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p124, %r128, 5;
	@%p124 bra 	$L__BB4_196;
// %bb.194:                             // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p127, %r128, 4;
	mov.u32 	%r179, %r14;
	@%p127 bra 	$L__BB4_211;
// %bb.195:                             // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p128, %r128, 5;
	mov.u32 	%r179, %r12;
	@%p128 bra 	$L__BB4_211;
	bra.uni 	$L__BB4_198;
$L__BB4_191:                            // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p130, %r128, 2;
	mov.u32 	%r179, %r172;
	@%p130 bra 	$L__BB4_211;
// %bb.192:                             // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p131, %r128, 3;
	mov.u32 	%r179, %r13;
	@%p131 bra 	$L__BB4_211;
	bra.uni 	$L__BB4_198;
$L__BB4_196:                            // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p125, %r128, 6;
	mov.u32 	%r179, %r44;
	@%p125 bra 	$L__BB4_211;
// %bb.197:                             // %step_dfa.exit70.5.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s32 	%p126, %r128, 7;
	mov.u32 	%r179, %r11;
	@%p126 bra 	$L__BB4_198;
	bra.uni 	$L__BB4_211;
$L__BB4_198:                            // %sw.default.i69.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 7;
	bra.uni 	$L__BB4_211;
$L__BB4_205:                            // %sw.bb.i65.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs15, %rs1, 255;
	setp.eq.s16 	%p139, %rs15, 34;
	@%p139 bra 	$L__BB4_209;
// %bb.206:                             // %sw.bb.i65.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 1;
	setp.eq.s16 	%p140, %rs15, 47;
	@%p140 bra 	$L__BB4_211;
// %bb.207:                             // %sw.bb.i65.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p141, %rs15, 39;
	@%p141 bra 	$L__BB4_210;
// %bb.208:                             // %if.then5.i66.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 7;
	bra.uni 	$L__BB4_211;
$L__BB4_201:                            // %sw.bb7.i60.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p135, %rs14, 42;
	@%p135 bra 	$L__BB4_204;
// %bb.202:                             // %sw.bb7.i60.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 2;
	setp.eq.s16 	%p136, %rs14, 47;
	@%p136 bra 	$L__BB4_211;
$L__BB4_203:                            // %if.end19.i64.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 0;
	bra.uni 	$L__BB4_211;
$L__BB4_209:                            // %if.then2.i67.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r179, %r44;
	bra.uni 	$L__BB4_211;
$L__BB4_210:                            // %if.end6.i68.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 0;
	bra.uni 	$L__BB4_211;
$L__BB4_190:                            // %if.then15.i62.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r179, %r44;
	bra.uni 	$L__BB4_211;
$L__BB4_204:                            // %if.then12.i63.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r179, 3;
$L__BB4_211:                            // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	or.b32  	%r29, %r27, %r129;
	shl.b32 	%r142, %r179, 24;
	shr.u32 	%r141, %r169, 28;
	setp.gt.s32 	%p142, %r141, 3;
	@%p142 bra 	$L__BB4_220;
// %bb.212:                             // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p148, %r141, 1;
	@%p148 bra 	$L__BB4_218;
// %bb.213:                             // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p151, %r141, 0;
	@%p151 bra 	$L__BB4_232;
// %bb.214:                             // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p152, %r141, 1;
	@%p152 bra 	$L__BB4_215;
	bra.uni 	$L__BB4_225;
$L__BB4_215:                            // %sw.bb7.i60.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs16, %rs1, 255;
	setp.gt.s16 	%p153, %rs16, 41;
	@%p153 bra 	$L__BB4_228;
// %bb.216:                             // %sw.bb7.i60.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p156, %rs16, 34;
	@%p156 bra 	$L__BB4_217;
// %bb.226:                             // %sw.bb7.i60.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p157, %rs16, 39;
	@%p157 bra 	$L__BB4_227;
	bra.uni 	$L__BB4_230;
$L__BB4_227:                            // %if.then18.i61.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 7;
	bra.uni 	$L__BB4_238;
$L__BB4_220:                            // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p143, %r141, 5;
	@%p143 bra 	$L__BB4_223;
// %bb.221:                             // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p146, %r141, 4;
	mov.u32 	%r180, %r14;
	@%p146 bra 	$L__BB4_238;
// %bb.222:                             // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p147, %r141, 5;
	mov.u32 	%r180, %r12;
	@%p147 bra 	$L__BB4_238;
	bra.uni 	$L__BB4_225;
$L__BB4_218:                            // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p149, %r141, 2;
	mov.u32 	%r180, %r172;
	@%p149 bra 	$L__BB4_238;
// %bb.219:                             // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p150, %r141, 3;
	mov.u32 	%r180, %r13;
	@%p150 bra 	$L__BB4_238;
	bra.uni 	$L__BB4_225;
$L__BB4_223:                            // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p144, %r141, 6;
	mov.u32 	%r180, %r44;
	@%p144 bra 	$L__BB4_238;
// %bb.224:                             // %step_dfa.exit70.6.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s32 	%p145, %r141, 7;
	mov.u32 	%r180, %r11;
	@%p145 bra 	$L__BB4_225;
	bra.uni 	$L__BB4_238;
$L__BB4_225:                            // %sw.default.i69.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 7;
	bra.uni 	$L__BB4_238;
$L__BB4_232:                            // %sw.bb.i65.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs17, %rs1, 255;
	setp.eq.s16 	%p158, %rs17, 34;
	@%p158 bra 	$L__BB4_236;
// %bb.233:                             // %sw.bb.i65.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 1;
	setp.eq.s16 	%p159, %rs17, 47;
	@%p159 bra 	$L__BB4_238;
// %bb.234:                             // %sw.bb.i65.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p160, %rs17, 39;
	@%p160 bra 	$L__BB4_237;
// %bb.235:                             // %if.then5.i66.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 7;
	bra.uni 	$L__BB4_238;
$L__BB4_228:                            // %sw.bb7.i60.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p154, %rs16, 42;
	@%p154 bra 	$L__BB4_231;
// %bb.229:                             // %sw.bb7.i60.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 2;
	setp.eq.s16 	%p155, %rs16, 47;
	@%p155 bra 	$L__BB4_238;
$L__BB4_230:                            // %if.end19.i64.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 0;
	bra.uni 	$L__BB4_238;
$L__BB4_236:                            // %if.then2.i67.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r180, %r44;
	bra.uni 	$L__BB4_238;
$L__BB4_237:                            // %if.end6.i68.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 0;
	bra.uni 	$L__BB4_238;
$L__BB4_217:                            // %if.then15.i62.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r180, %r44;
	bra.uni 	$L__BB4_238;
$L__BB4_231:                            // %if.then12.i63.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r180, 3;
$L__BB4_238:                            // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	or.b32  	%r31, %r29, %r142;
	shl.b32 	%r154, %r180, 28;
	setp.gt.s32 	%p161, %r9, 3;
	@%p161 bra 	$L__BB4_244;
// %bb.239:                             // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p167, %r9, 1;
	@%p167 bra 	$L__BB4_242;
// %bb.240:                             // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p170, %r9, 0;
	@%p170 bra 	$L__BB4_18;
// %bb.241:                             // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p171, %r9, 1;
	@%p171 bra 	$L__BB4_24;
	bra.uni 	$L__BB4_33;
$L__BB4_24:                             // %sw.bb7.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs18, %rs1, 255;
	setp.gt.s16 	%p172, %rs18, 41;
	@%p172 bra 	$L__BB4_28;
// %bb.25:                              // %sw.bb7.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p175, %rs18, 34;
	@%p175 bra 	$L__BB4_31;
// %bb.26:                              // %sw.bb7.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p176, %rs18, 39;
	@%p176 bra 	$L__BB4_27;
	bra.uni 	$L__BB4_32;
$L__BB4_27:                             // %if.then18.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r172, 7;
	bra.uni 	$L__BB4_34;
$L__BB4_244:                            // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.gt.s32 	%p162, %r9, 5;
	@%p162 bra 	$L__BB4_247;
// %bb.245:                             // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p165, %r9, 4;
	mov.u32 	%r172, %r14;
	@%p165 bra 	$L__BB4_34;
// %bb.246:                             // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p166, %r9, 5;
	mov.u32 	%r172, %r12;
	@%p166 bra 	$L__BB4_34;
	bra.uni 	$L__BB4_33;
$L__BB4_242:                            // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p168, %r9, 2;
	@%p168 bra 	$L__BB4_34;
// %bb.243:                             // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p169, %r9, 3;
	mov.u32 	%r172, %r13;
	@%p169 bra 	$L__BB4_34;
	bra.uni 	$L__BB4_33;
$L__BB4_247:                            // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p163, %r9, 6;
	mov.u32 	%r172, %r44;
	@%p163 bra 	$L__BB4_34;
// %bb.248:                             // %step_dfa.exit70.7.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s32 	%p164, %r9, 7;
	mov.u32 	%r172, %r11;
	@%p164 bra 	$L__BB4_34;
	bra.uni 	$L__BB4_33;
$L__BB4_18:                             // %sw.bb.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	and.b16  	%rs19, %rs1, 255;
	mov.b32 	%r172, 1;
	setp.eq.s16 	%p177, %rs19, 47;
	@%p177 bra 	$L__BB4_34;
// %bb.19:                              // %sw.bb.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.eq.s16 	%p178, %rs19, 39;
	@%p178 bra 	$L__BB4_22;
// %bb.20:                              // %sw.bb.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p179, %rs19, 34;
	@%p179 bra 	$L__BB4_23;
// %bb.21:                              // %if.then2.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r172, %r44;
	bra.uni 	$L__BB4_34;
$L__BB4_28:                             // %sw.bb7.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r172, 2;
	setp.eq.s16 	%p173, %rs18, 47;
	@%p173 bra 	$L__BB4_34;
// %bb.29:                              // %sw.bb7.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	setp.ne.s16 	%p174, %rs18, 42;
	@%p174 bra 	$L__BB4_32;
// %bb.30:                              // %if.then12.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r172, 3;
	bra.uni 	$L__BB4_34;
$L__BB4_22:                             // %if.then5.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r172, 7;
	bra.uni 	$L__BB4_34;
$L__BB4_23:                             // %if.end6.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r172, 0;
	bra.uni 	$L__BB4_34;
$L__BB4_32:                             // %if.end19.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.b32 	%r172, 0;
	bra.uni 	$L__BB4_34;
$L__BB4_31:                             // %if.then15.i.i
                                        //   in Loop: Header=BB4_3 Depth=1
	mov.u32 	%r172, %r44;
	bra.uni 	$L__BB4_34;
$L__BB4_35:                             // %for.cond.cleanup.i
	shl.b32 	%r165, %r1, 1;
	mul.wide.u32 	%rd7, %r165, 4;
	add.s64 	%rd8, %rd1, %rd7;
	st.global.u32 	[%rd8], %r169;
	st.global.u32 	[%rd8+4], %r172;
$L__BB4_36:                             // %kern_dfa_monoid.exit
	ret;
                                        // -- End function
}
	// .globl	gpu_dfa_mask            // -- Begin function gpu_dfa_mask
.visible .entry gpu_dfa_mask(
	.param .u64 gpu_dfa_mask_param_0,
	.param .u32 gpu_dfa_mask_param_1,
	.param .u32 gpu_dfa_mask_param_2,
	.param .u64 gpu_dfa_mask_param_3,
	.param .u64 gpu_dfa_mask_param_4,
	.param .u64 gpu_dfa_mask_param_5
)                                       // @gpu_dfa_mask
{
	.reg .pred 	%p<56>;
	.reg .b16 	%rs<9>;
	.reg .b32 	%r<110>;
	.reg .b64 	%rd<20>;

// %bb.0:
	ld.param.u32 	%r46, [gpu_dfa_mask_param_2];
	mov.u32 	%r1, %tid.x;
	mov.u32 	%r47, %ctaid.x;
	mov.u32 	%r48, %ntid.x;
	mul.lo.s32 	%r2, %r47, %r48;
	add.s32 	%r3, %r2, %r1;
	setp.ge.u32 	%p1, %r3, %r46;
	@%p1 bra 	$L__BB5_7;
// %bb.1:                               // %if.end.i
	ld.param.u32 	%r45, [gpu_dfa_mask_param_1];
	ld.param.u64 	%rd7, [gpu_dfa_mask_param_0];
	ld.param.u64 	%rd8, [gpu_dfa_mask_param_5];
	cvta.to.global.u64 	%rd1, %rd8;
	ld.param.u64 	%rd9, [gpu_dfa_mask_param_4];
	cvta.to.global.u64 	%rd2, %rd9;
	ld.param.u64 	%rd10, [gpu_dfa_mask_param_3];
	cvta.to.global.u64 	%rd3, %rd10;
	cvta.to.global.u64 	%rd4, %rd7;
	shl.b32 	%r4, %r3, 6;
	cvt.u64.u32 	%rd5, %r3;
	mul.wide.u32 	%rd11, %r3, 4;
	add.s64 	%rd12, %rd3, %rd11;
	ld.global.u32 	%r105, [%rd12];
	shl.b32 	%r6, %r3, 4;
	shl.b32 	%r50, %r2, 9;
	shl.b32 	%r51, %r1, 9;
	add.s32 	%r52, %r50, %r51;
	or.b32  	%r9, %r52, 8;
	mov.b32 	%r49, 0;
	mov.u32 	%r8, %r4;
	mov.u32 	%r108, %r49;
	mov.u32 	%r12, %r49;
	bra.uni 	$L__BB5_2;
$L__BB5_5:                              // %for.cond.cleanup4.i
                                        //   in Loop: Header=BB5_2 Depth=1
	add.s32 	%r92, %r12, %r6;
	mul.wide.u32 	%rd16, %r92, 4;
	add.s64 	%rd17, %rd2, %rd16;
	st.global.u32 	[%rd17], %r104;
	add.s32 	%r12, %r12, 1;
	add.s32 	%r9, %r9, 32;
	add.s32 	%r8, %r8, 4;
	setp.eq.s32 	%p55, %r12, 16;
	@%p55 bra 	$L__BB5_6;
$L__BB5_2:                              // %for.cond2.preheader.i
                                        // =>This Loop Header: Depth=1
                                        //     Child Loop BB5_3 Depth 2
	shl.b32 	%r54, %r12, 2;
	add.s32 	%r55, %r54, %r4;
	cvt.u64.u32 	%rd13, %r55;
	add.s64 	%rd6, %rd4, %rd13;
	mov.u32 	%r99, %r8;
	mov.u32 	%r100, %r49;
	mov.u32 	%r103, %r49;
	mov.u32 	%r104, %r49;
	bra.uni 	$L__BB5_3;
$L__BB5_4:                              // %for.body5.if.end79_crit_edge.i
                                        //   in Loop: Header=BB5_3 Depth=2
	shl.b32 	%r106, %r103, 3;
	mov.b32 	%r107, 0;
	mov.u32 	%r105, %r18;
$L__BB5_56:                             // %if.end79.i
                                        //   in Loop: Header=BB5_3 Depth=2
	add.s32 	%r99, %r99, 1;
	shl.b32 	%r91, %r107, %r106;
	or.b32  	%r104, %r91, %r104;
	add.s32 	%r103, %r103, 1;
	add.s32 	%r100, %r100, 8;
	setp.eq.s32 	%p54, %r100, 32;
	@%p54 bra 	$L__BB5_5;
$L__BB5_3:                              // %for.body5.i
                                        //   Parent Loop BB5_2 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	mov.u32 	%r18, %r105;
	setp.lt.u32 	%p2, %r99, %r45;
	@%p2 bra 	$L__BB5_8;
	bra.uni 	$L__BB5_4;
$L__BB5_8:                              // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	ld.global.u32 	%r58, [%rd6];
	shr.u32 	%r23, %r58, %r100;
	and.b32  	%r24, %r23, 255;
	mov.b32 	%r57, 5;
	setp.gt.s32 	%p3, %r18, 3;
	@%p3 bra 	$L__BB5_16;
// %bb.9:                               // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.gt.s32 	%p9, %r18, 1;
	@%p9 bra 	$L__BB5_13;
// %bb.10:                              // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p12, %r18, 0;
	@%p12 bra 	$L__BB5_23;
// %bb.11:                              // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p13, %r18, 1;
	@%p13 bra 	$L__BB5_29;
	bra.uni 	$L__BB5_12;
$L__BB5_29:                             // %sw.bb7.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	cvt.u16.u32 	%rs2, %r23;
	and.b16  	%rs1, %rs2, 255;
	setp.gt.s16 	%p22, %rs1, 41;
	@%p22 bra 	$L__BB5_33;
// %bb.30:                              // %sw.bb7.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s16 	%p25, %rs1, 34;
	@%p25 bra 	$L__BB5_36;
// %bb.31:                              // %sw.bb7.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s16 	%p26, %rs1, 39;
	@%p26 bra 	$L__BB5_32;
	bra.uni 	$L__BB5_37;
$L__BB5_32:                             // %if.then18.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.b32 	%r105, 7;
	bra.uni 	$L__BB5_40;
$L__BB5_16:                             // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.gt.s32 	%p4, %r18, 5;
	@%p4 bra 	$L__BB5_20;
// %bb.17:                              // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p7, %r18, 4;
	@%p7 bra 	$L__BB5_39;
// %bb.18:                              // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p8, %r18, 5;
	@%p8 bra 	$L__BB5_19;
	bra.uni 	$L__BB5_12;
$L__BB5_19:                             // %sw.bb32.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p16, %r24, 34;
	selp.b32 	%r60, 0, 5, %p16;
	setp.eq.s32 	%p17, %r24, 92;
	selp.b32 	%r105, 6, %r60, %p17;
	bra.uni 	$L__BB5_40;
$L__BB5_13:                             // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p10, %r18, 2;
	@%p10 bra 	$L__BB5_38;
// %bb.14:                              // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p11, %r18, 3;
	@%p11 bra 	$L__BB5_15;
	bra.uni 	$L__BB5_12;
$L__BB5_15:                             // %sw.bb22.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p20, %r24, 42;
	selp.b32 	%r105, 4, 3, %p20;
	bra.uni 	$L__BB5_40;
$L__BB5_20:                             // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p5, %r18, 6;
	mov.u32 	%r105, %r57;
	@%p5 bra 	$L__BB5_40;
// %bb.21:                              // %if.then9.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p6, %r18, 7;
	@%p6 bra 	$L__BB5_22;
	bra.uni 	$L__BB5_12;
$L__BB5_22:                             // %sw.bb40.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p14, %r24, 39;
	selp.b32 	%r59, 0, 7, %p14;
	setp.eq.s32 	%p15, %r24, 92;
	selp.b32 	%r105, 8, %r59, %p15;
	bra.uni 	$L__BB5_40;
$L__BB5_23:                             // %sw.bb.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	cvt.u16.u32 	%rs4, %r23;
	and.b16  	%rs3, %rs4, 255;
	mov.b32 	%r105, 1;
	setp.eq.s16 	%p27, %rs3, 47;
	@%p27 bra 	$L__BB5_40;
// %bb.24:                              // %sw.bb.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s16 	%p28, %rs3, 39;
	@%p28 bra 	$L__BB5_27;
// %bb.25:                              // %sw.bb.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.ne.s16 	%p29, %rs3, 34;
	@%p29 bra 	$L__BB5_28;
// %bb.26:                              // %if.then2.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.u32 	%r105, %r57;
	bra.uni 	$L__BB5_40;
$L__BB5_39:                             // %sw.bb25.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p18, %r24, 42;
	selp.b32 	%r61, 4, 3, %p18;
	setp.eq.s32 	%p19, %r24, 47;
	selp.b32 	%r105, 0, %r61, %p19;
	bra.uni 	$L__BB5_40;
$L__BB5_38:                             // %sw.bb20.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p21, %r24, 10;
	selp.b32 	%r105, 0, 2, %p21;
	bra.uni 	$L__BB5_40;
$L__BB5_12:                             // %sw.default.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.b32 	%r105, 7;
	bra.uni 	$L__BB5_40;
$L__BB5_33:                             // %sw.bb7.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.b32 	%r105, 2;
	setp.eq.s16 	%p23, %rs1, 47;
	@%p23 bra 	$L__BB5_40;
// %bb.34:                              // %sw.bb7.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.ne.s16 	%p24, %rs1, 42;
	@%p24 bra 	$L__BB5_37;
// %bb.35:                              // %if.then12.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.b32 	%r105, 3;
	bra.uni 	$L__BB5_40;
$L__BB5_27:                             // %if.then5.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.b32 	%r105, 7;
	bra.uni 	$L__BB5_40;
$L__BB5_28:                             // %if.end6.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.b32 	%r105, 0;
	bra.uni 	$L__BB5_40;
$L__BB5_37:                             // %if.end19.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.b32 	%r105, 0;
	bra.uni 	$L__BB5_40;
$L__BB5_36:                             // %if.then15.i.i
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.u32 	%r105, %r57;
$L__BB5_40:                             // %step_dfa.exit.i
                                        //   in Loop: Header=BB5_3 Depth=2
	add.s32 	%r72, %r18, -2;
	setp.gt.u32 	%p30, %r72, 2;
	@%p30 bra 	$L__BB5_42;
// %bb.41:                              // %if.then15.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p53, %r24, 10;
	selp.b32 	%r107, 10, 32, %p53;
	mov.u32 	%r106, %r100;
	bra.uni 	$L__BB5_56;
$L__BB5_42:                             // %if.else.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p31, %r18, 1;
	and.b32  	%r75, %r105, 14;
	setp.eq.s32 	%p32, %r75, 2;
	and.pred  	%p33, %p31, %p32;
	mov.b32 	%r73, 32;
	mov.u32 	%r106, %r100;
	mov.u32 	%r107, %r73;
	@%p33 bra 	$L__BB5_56;
// %bb.43:                              // %if.else22.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.gt.u32 	%p34, %r18, 1;
	setp.ne.s32 	%p35, %r24, 47;
	or.pred  	%p36, %p34, %p35;
	@%p36 bra 	$L__BB5_48;
// %bb.44:                              // %if.then28.i
                                        //   in Loop: Header=BB5_3 Depth=2
	add.s32 	%r32, %r99, 1;
	setp.ge.u32 	%p50, %r32, %r45;
	mov.b32 	%r83, 47;
	mov.u32 	%r106, %r100;
	mov.u32 	%r107, %r83;
	@%p50 bra 	$L__BB5_56;
// %bb.45:                              // %if.then31.i
                                        //   in Loop: Header=BB5_3 Depth=2
	and.b32  	%r85, %r32, -4;
	cvt.u64.u32 	%rd14, %r85;
	add.s64 	%rd15, %rd4, %rd14;
	ld.global.u32 	%r86, [%rd15];
	add.s32 	%r87, %r9, %r100;
	and.b32  	%r88, %r87, 24;
	shr.u32 	%r89, %r86, %r88;
	cvt.u16.u32 	%rs8, %r89;
	and.b16  	%rs7, %rs8, 255;
	setp.eq.s16 	%p51, %rs7, 42;
	mov.u32 	%r106, %r100;
	mov.u32 	%r107, %r73;
	@%p51 bra 	$L__BB5_56;
// %bb.46:                              // %if.then31.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s16 	%p52, %rs7, 47;
	mov.u32 	%r106, %r100;
	mov.u32 	%r107, %r73;
	@%p52 bra 	$L__BB5_56;
// %bb.47:                              // %if.then31.i.if.end79.i_crit_edge
                                        //   in Loop: Header=BB5_3 Depth=2
	mov.u32 	%r106, %r100;
	mov.u32 	%r107, %r83;
	bra.uni 	$L__BB5_56;
$L__BB5_48:                             // %if.else40.i
                                        //   in Loop: Header=BB5_3 Depth=2
	add.s32 	%r76, %r18, -5;
	setp.gt.u32 	%p37, %r76, 1;
	@%p37 bra 	$L__BB5_50;
// %bb.49:                              // %if.then44.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p48, %r18, 5;
	setp.eq.s32 	%p49, %r105, 0;
	selp.b32 	%r82, 34, 32, %p48;
	selp.b32 	%r107, %r82, 32, %p49;
	mov.u32 	%r106, %r100;
	bra.uni 	$L__BB5_56;
$L__BB5_50:                             // %if.else48.i
                                        //   in Loop: Header=BB5_3 Depth=2
	add.s32 	%r77, %r18, -7;
	setp.gt.u32 	%p38, %r77, 1;
	@%p38 bra 	$L__BB5_52;
// %bb.51:                              // %if.then52.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p46, %r18, 7;
	setp.eq.s32 	%p47, %r105, 0;
	selp.b32 	%r81, 39, 32, %p46;
	selp.b32 	%r107, %r81, 32, %p47;
	mov.u32 	%r106, %r100;
	bra.uni 	$L__BB5_56;
$L__BB5_52:                             // %if.else58.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s32 	%p39, %r18, 0;
	setp.eq.s32 	%p41, %r105, 0;
	and.pred  	%p42, %p31, %p41;
	or.pred  	%p43, %p39, %p42;
	mov.u32 	%r106, %r100;
	mov.u32 	%r107, %r24;
	@!%p43 bra 	$L__BB5_56;
	bra.uni 	$L__BB5_53;
$L__BB5_53:                             // %if.then64.i
                                        //   in Loop: Header=BB5_3 Depth=2
	cvt.u16.u32 	%rs6, %r23;
	and.b16  	%rs5, %rs6, 255;
	setp.eq.s16 	%p44, %rs5, 123;
	@%p44 bra 	$L__BB5_57;
// %bb.54:                              // %if.then64.i
                                        //   in Loop: Header=BB5_3 Depth=2
	setp.eq.s16 	%p45, %rs5, 125;
	mov.u32 	%r106, %r100;
	mov.u32 	%r107, %r24;
	@%p45 bra 	$L__BB5_55;
	bra.uni 	$L__BB5_56;
$L__BB5_55:                             // %if.then70.i
                                        //   in Loop: Header=BB5_3 Depth=2
	add.s32 	%r108, %r108, -1;
	mov.b32 	%r107, 125;
	mov.u32 	%r106, %r100;
	bra.uni 	$L__BB5_56;
$L__BB5_57:                             // %if.then66.i
                                        //   in Loop: Header=BB5_3 Depth=2
	add.s32 	%r108, %r108, 1;
	mov.b32 	%r107, 123;
	mov.u32 	%r106, %r100;
	bra.uni 	$L__BB5_56;
$L__BB5_6:                              // %for.cond.cleanup.i
	shl.b64 	%rd18, %rd5, 2;
	add.s64 	%rd19, %rd1, %rd18;
	st.global.u32 	[%rd19], %r108;
$L__BB5_7:                              // %kern_dfa_mask.exit
	ret;
                                        // -- End function
}
	// .globl	gpu_sha256_pages        // -- Begin function gpu_sha256_pages
.visible .entry gpu_sha256_pages(
	.param .u64 gpu_sha256_pages_param_0,
	.param .u32 gpu_sha256_pages_param_1,
	.param .u32 gpu_sha256_pages_param_2,
	.param .u64 gpu_sha256_pages_param_3
)                                       // @gpu_sha256_pages
{
	.local .align 4 .b8 	__local_depot6[256];
	.reg .b64 	%SP;
	.reg .b64 	%SPL;
	.reg .pred 	%p<19>;
	.reg .b32 	%r<175>;
	.reg .b64 	%rd<65>;

// %bb.0:
	mov.u64 	%SPL, __local_depot6;
	ld.param.u32 	%r60, [gpu_sha256_pages_param_2];
	mov.u32 	%r1, %tid.x;
	mov.u32 	%r61, %ctaid.x;
	mov.u32 	%r62, %ntid.x;
	mul.lo.s32 	%r2, %r61, %r62;
	add.s32 	%r3, %r2, %r1;
	setp.ge.u32 	%p1, %r3, %r60;
	@%p1 bra 	$L__BB6_23;
// %bb.1:                               // %if.end.i
	ld.param.u32 	%r59, [gpu_sha256_pages_param_1];
	shl.b32 	%r4, %r3, 12;
	setp.le.u32 	%p2, %r59, %r4;
	@%p2 bra 	$L__BB6_23;
// %bb.2:                               // %if.end3.i
	ld.param.u64 	%rd28, [gpu_sha256_pages_param_0];
	ld.param.u64 	%rd29, [gpu_sha256_pages_param_3];
	cvta.to.global.u64 	%rd1, %rd29;
	cvta.to.global.u64 	%rd2, %rd28;
	add.u64 	%rd3, %SPL, 0;
	sub.s32 	%r72, %r59, %r4;
	min.u32 	%r5, %r72, 4096;
	shl.b32 	%r6, %r5, 3;
	add.s32 	%r73, %r5, 72;
	shr.u32 	%r7, %r73, 6;
	and.b32  	%r8, %r6, 248;
	shl.b32 	%r74, %r2, 12;
	shl.b32 	%r75, %r1, 12;
	add.s32 	%r76, %r74, %r75;
	cvt.u64.u32 	%rd61, %r76;
	neg.s32 	%r77, %r5;
	cvt.s64.s32 	%rd32, %r77;
	add.s64 	%rd5, %rd32, 3;
	add.s64 	%rd6, %rd32, 2;
	add.s64 	%rd7, %rd32, 1;
	cvt.u64.u32 	%rd33, %r72;
	min.u64 	%rd59, %rd33, 4096;
	mov.b32 	%r160, 0;
	mov.b32 	%r159, 1541459225;
	mov.b32 	%r158, 528734635;
	mov.b32 	%r157, -1694144372;
	mov.b32 	%r156, 1359893119;
	mov.b32 	%r155, -1521486534;
	mov.b32 	%r154, 1013904242;
	mov.b32 	%r153, -1150833019;
	mov.b32 	%r152, 1779033703;
	mov.u64 	%rd31, 0;
	mov.u64 	%rd60, %rd31;
$L__BB6_3:                              // %for.body.i
                                        // =>This Loop Header: Depth=1
                                        //     Child Loop BB6_4 Depth 2
                                        //     Child Loop BB6_18 Depth 2
                                        //     Child Loop BB6_20 Depth 2
	shl.b32 	%r79, %r160, 6;
	add.s32 	%r160, %r160, 1;
	or.b32  	%r19, %r79, 60;
	add.s64 	%rd12, %rd5, %rd60;
	add.s64 	%rd13, %rd6, %rd60;
	add.s64 	%rd14, %rd7, %rd60;
	mov.b32 	%r161, 488;
	setp.ne.s32 	%p12, %r160, %r7;
	mov.u64 	%rd62, %rd31;
	bra.uni 	$L__BB6_4;
$L__BB6_15:                             // %if.then22.3.i
                                        //   in Loop: Header=BB6_4 Depth=2
	and.b64  	%rd45, %rd58, 4294967295;
	add.s64 	%rd46, %rd2, %rd45;
	ld.global.u8 	%r165, [%rd46+3];
$L__BB6_16:                             // %if.end38.3.i
                                        //   in Loop: Header=BB6_4 Depth=2
	shl.b32 	%r87, %r162, 16;
	or.b32  	%r28, %r163, %r87;
	add.s32 	%r33, %r28, %r164;
	shl.b32 	%r98, %r33, 8;
	or.b32  	%r99, %r165, %r98;
	add.s64 	%rd47, %rd3, %rd62;
	st.local.u32 	[%rd47], %r99;
	add.s64 	%rd62, %rd62, 4;
	cvt.u32.u64 	%r100, %rd62;
	add.s32 	%r161, %r161, -32;
	setp.eq.s32 	%p15, %r100, 64;
	@%p15 bra 	$L__BB6_17;
$L__BB6_4:                              // %for.cond14.preheader.i
                                        //   Parent Loop BB6_3 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	add.s64 	%rd16, %rd60, %rd62;
	cvt.u32.u64 	%r80, %rd16;
	setp.lt.u32 	%p3, %r80, %r5;
	add.s64 	%rd58, %rd61, %rd62;
	@%p3 bra 	$L__BB6_5;
	bra.uni 	$L__BB6_6;
$L__BB6_5:                              // %if.then22.i
                                        //   in Loop: Header=BB6_4 Depth=2
	and.b64  	%rd36, %rd58, 4294967295;
	add.s64 	%rd37, %rd2, %rd36;
	ld.global.u8 	%r162, [%rd37];
	bra.uni 	$L__BB6_7;
$L__BB6_6:                              // %if.else.i
                                        //   in Loop: Header=BB6_4 Depth=2
	cvt.u32.u64 	%r81, %rd62;
	cvt.u32.u64 	%r82, %rd59;
	setp.eq.s32 	%p4, %r82, %r81;
	selp.b32 	%r162, 128, 0, %p4;
$L__BB6_7:                              // %if.end38.i
                                        //   in Loop: Header=BB6_4 Depth=2
	add.s32 	%r84, %r80, 1;
	setp.lt.u32 	%p5, %r84, %r5;
	@%p5 bra 	$L__BB6_9;
	bra.uni 	$L__BB6_8;
$L__BB6_9:                              // %if.then22.1.i
                                        //   in Loop: Header=BB6_4 Depth=2
	and.b64  	%rd39, %rd58, 4294967295;
	add.s64 	%rd40, %rd2, %rd39;
	ld.global.u8 	%r86, [%rd40+1];
	shl.b32 	%r163, %r86, 8;
	bra.uni 	$L__BB6_10;
$L__BB6_8:                              // %if.else.1.i
                                        //   in Loop: Header=BB6_4 Depth=2
	add.s64 	%rd17, %rd14, %rd62;
	cvt.u32.u64 	%r85, %rd17;
	setp.eq.s32 	%p6, %r85, 0;
	selp.b32 	%r163, 32768, 0, %p6;
$L__BB6_10:                             // %if.end38.1.i
                                        //   in Loop: Header=BB6_4 Depth=2
	add.s32 	%r29, %r80, 2;
	setp.lt.u32 	%p7, %r29, %r5;
	@%p7 bra 	$L__BB6_12;
	bra.uni 	$L__BB6_11;
$L__BB6_12:                             // %if.then22.2.i
                                        //   in Loop: Header=BB6_4 Depth=2
	and.b64  	%rd42, %rd58, 4294967295;
	add.s64 	%rd43, %rd2, %rd42;
	ld.global.u8 	%r164, [%rd43+2];
	bra.uni 	$L__BB6_13;
$L__BB6_11:                             // %if.else.2.i
                                        //   in Loop: Header=BB6_4 Depth=2
	add.s64 	%rd18, %rd13, %rd62;
	cvt.u32.u64 	%r89, %rd18;
	setp.eq.s32 	%p9, %r89, 0;
	setp.lt.u32 	%p10, %r29, %r19;
	shr.u32 	%r90, %r6, %r161;
	and.b32  	%r91, %r90, 255;
	selp.b32 	%r92, 0, %r91, %p10;
	selp.b32 	%r93, 0, %r92, %p12;
	selp.b32 	%r164, 128, %r93, %p9;
$L__BB6_13:                             // %if.end38.2.i
                                        //   in Loop: Header=BB6_4 Depth=2
	add.s32 	%r34, %r80, 3;
	setp.lt.u32 	%p11, %r34, %r5;
	@%p11 bra 	$L__BB6_15;
// %bb.14:                              // %if.else.3.i
                                        //   in Loop: Header=BB6_4 Depth=2
	add.s64 	%rd19, %rd12, %rd62;
	cvt.u32.u64 	%r95, %rd19;
	setp.eq.s32 	%p13, %r95, 0;
	setp.lt.u32 	%p14, %r34, %r19;
	selp.b32 	%r96, 0, %r8, %p14;
	selp.b32 	%r97, 0, %r96, %p12;
	selp.b32 	%r165, 128, %r97, %p13;
	bra.uni 	$L__BB6_16;
$L__BB6_17:                             // %for.body46.preheader.i
                                        //   in Loop: Header=BB6_3 Depth=1
	ld.local.u32 	%r166, [%rd3];
	mov.u64 	%rd63, 0;
$L__BB6_18:                             // %for.body46.i
                                        //   Parent Loop BB6_3 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	add.s64 	%rd49, %rd3, %rd63;
	ld.local.u32 	%r40, [%rd49+4];
	shf.l.wrap.b32 	%r101, %r40, %r40, 25;
	shf.l.wrap.b32 	%r102, %r40, %r40, 14;
	xor.b32  	%r103, %r101, %r102;
	shr.u32 	%r104, %r40, 3;
	xor.b32  	%r105, %r103, %r104;
	ld.local.u32 	%r106, [%rd49+56];
	shf.l.wrap.b32 	%r107, %r106, %r106, 15;
	shf.l.wrap.b32 	%r108, %r106, %r106, 13;
	xor.b32  	%r109, %r107, %r108;
	shr.u32 	%r110, %r106, 10;
	xor.b32  	%r111, %r109, %r110;
	ld.local.u32 	%r112, [%rd49+36];
	add.s32 	%r113, %r112, %r166;
	add.s32 	%r114, %r113, %r105;
	add.s32 	%r115, %r114, %r111;
	st.local.u32 	[%rd49+64], %r115;
	add.s64 	%rd63, %rd63, 4;
	cvt.u32.u64 	%r116, %rd63;
	setp.ne.s32 	%p16, %r116, 192;
	mov.u32 	%r166, %r40;
	@%p16 bra 	$L__BB6_18;
// %bb.19:                              // %for.body93.i.preheader
                                        //   in Loop: Header=BB6_3 Depth=1
	mov.u64 	%rd64, 0;
	mov.u32 	%r167, %r159;
	mov.u32 	%r168, %r158;
	mov.u32 	%r169, %r157;
	mov.u32 	%r170, %r156;
	mov.u32 	%r171, %r155;
	mov.u32 	%r172, %r154;
	mov.u32 	%r173, %r153;
	mov.u32 	%r174, %r152;
$L__BB6_20:                             // %for.body93.i
                                        //   Parent Loop BB6_3 Depth=1
                                        // =>  This Inner Loop Header: Depth=2
	mov.u32 	%r56, %r174;
	mov.u32 	%r55, %r173;
	mov.u32 	%r54, %r172;
	mov.u32 	%r52, %r170;
	mov.u32 	%r51, %r169;
	mov.u32 	%r50, %r168;
	shf.l.wrap.b32 	%r117, %r52, %r52, 26;
	shf.l.wrap.b32 	%r118, %r52, %r52, 21;
	xor.b32  	%r119, %r117, %r118;
	shf.l.wrap.b32 	%r120, %r52, %r52, 7;
	xor.b32  	%r121, %r119, %r120;
	and.b32  	%r122, %r52, %r51;
	not.b32 	%r123, %r52;
	and.b32  	%r124, %r50, %r123;
	or.b32  	%r125, %r124, %r122;
	mov.u64 	%rd51, SHA256_K;
	add.s64 	%rd52, %rd51, %rd64;
	ld.global.nc.u32 	%r126, [%rd52];
	add.s64 	%rd53, %rd3, %rd64;
	ld.local.u32 	%r127, [%rd53];
	add.s32 	%r128, %r125, %r167;
	add.s32 	%r129, %r128, %r121;
	add.s32 	%r130, %r129, %r126;
	add.s32 	%r131, %r130, %r127;
	shf.l.wrap.b32 	%r132, %r56, %r56, 30;
	shf.l.wrap.b32 	%r133, %r56, %r56, 19;
	xor.b32  	%r134, %r132, %r133;
	shf.l.wrap.b32 	%r135, %r56, %r56, 10;
	xor.b32  	%r136, %r134, %r135;
	xor.b32  	%r137, %r55, %r54;
	and.b32  	%r138, %r137, %r56;
	and.b32  	%r139, %r55, %r54;
	xor.b32  	%r140, %r138, %r139;
	add.s32 	%r141, %r136, %r140;
	add.s32 	%r170, %r131, %r171;
	add.s32 	%r174, %r141, %r131;
	add.s64 	%rd64, %rd64, 4;
	cvt.u32.u64 	%r142, %rd64;
	setp.eq.s32 	%p17, %r142, 256;
	mov.u32 	%r167, %r50;
	mov.u32 	%r168, %r51;
	mov.u32 	%r169, %r52;
	mov.u32 	%r171, %r54;
	mov.u32 	%r172, %r55;
	mov.u32 	%r173, %r56;
	@%p17 bra 	$L__BB6_21;
	bra.uni 	$L__BB6_20;
$L__BB6_21:                             // %for.cond.cleanup92.i
                                        //   in Loop: Header=BB6_3 Depth=1
	add.s32 	%r152, %r174, %r152;
	add.s32 	%r153, %r56, %r153;
	add.s32 	%r154, %r55, %r154;
	add.s32 	%r155, %r54, %r155;
	add.s32 	%r156, %r170, %r156;
	add.s32 	%r157, %r52, %r157;
	add.s32 	%r158, %r51, %r158;
	add.s32 	%r159, %r50, %r159;
	add.s64 	%rd61, %rd61, 64;
	add.s64 	%rd60, %rd60, 64;
	add.s64 	%rd59, %rd59, -64;
	@%p12 bra 	$L__BB6_3;
// %bb.22:                              // %for.cond.cleanup.i
	shl.b32 	%r143, %r3, 3;
	prmt.b32 	%r144, %r152, 0, 291;
	mul.wide.u32 	%rd54, %r143, 4;
	add.s64 	%rd55, %rd1, %rd54;
	st.global.u32 	[%rd55], %r144;
	prmt.b32 	%r145, %r153, 0, 291;
	st.global.u32 	[%rd55+4], %r145;
	prmt.b32 	%r146, %r154, 0, 291;
	st.global.u32 	[%rd55+8], %r146;
	prmt.b32 	%r147, %r155, 0, 291;
	st.global.u32 	[%rd55+12], %r147;
	prmt.b32 	%r148, %r156, 0, 291;
	st.global.u32 	[%rd55+16], %r148;
	prmt.b32 	%r149, %r157, 0, 291;
	st.global.u32 	[%rd55+20], %r149;
	prmt.b32 	%r150, %r158, 0, 291;
	st.global.u32 	[%rd55+24], %r150;
	prmt.b32 	%r151, %r159, 0, 291;
	st.global.u32 	[%rd55+28], %r151;
$L__BB6_23:                             // %kern_sha256_pages.exit
	ret;
                                        // -- End function
}
	// .globl	gpu_aarch64_encode      // -- Begin function gpu_aarch64_encode
.visible .entry gpu_aarch64_encode(
	.param .u64 gpu_aarch64_encode_param_0,
	.param .u32 gpu_aarch64_encode_param_1,
	.param .u64 gpu_aarch64_encode_param_2
)                                       // @gpu_aarch64_encode
{
	.reg .pred 	%p<100>;
	.reg .b32 	%r<286>;
	.reg .b64 	%rd<9>;

// %bb.0:
	ld.param.u32 	%r74, [gpu_aarch64_encode_param_1];
	mov.u32 	%r75, %tid.x;
	mov.u32 	%r76, %ctaid.x;
	mov.u32 	%r77, %ntid.x;
	mad.lo.s32 	%r1, %r76, %r77, %r75;
	setp.ge.u32 	%p1, %r1, %r74;
	@%p1 bra 	$L__BB7_167;
// %bb.1:                               // %if.end.i
	ld.param.u64 	%rd3, [gpu_aarch64_encode_param_0];
	ld.param.u64 	%rd4, [gpu_aarch64_encode_param_2];
	cvta.to.global.u64 	%rd1, %rd4;
	cvta.to.global.u64 	%rd2, %rd3;
	shl.b32 	%r80, %r1, 2;
	mul.wide.u32 	%rd5, %r80, 4;
	add.s64 	%rd6, %rd2, %rd5;
	ld.global.u32 	%r79, [%rd6];
	ld.global.u32 	%r2, [%rd6+4];
	ld.global.u32 	%r3, [%rd6+8];
	and.b32  	%r5, %r2, 31;
	bfe.u32 	%r6, %r2, 8, 5;
	bfe.u32 	%r7, %r2, 16, 5;
	mov.b32 	%r285, -721215457;
	setp.gt.s32 	%p2, %r79, 33;
	@%p2 bra 	$L__BB7_66;
	bra.uni 	$L__BB7_2;
$L__BB7_66:                             // %if.end.i
	setp.gt.s32 	%p3, %r79, 50;
	@%p3 bra 	$L__BB7_99;
// %bb.67:                              // %if.end.i
	setp.gt.s32 	%p28, %r79, 41;
	@%p28 bra 	$L__BB7_83;
	bra.uni 	$L__BB7_68;
$L__BB7_83:                             // %if.end.i
	setp.gt.s32 	%p29, %r79, 45;
	@%p29 bra 	$L__BB7_91;
	bra.uni 	$L__BB7_84;
$L__BB7_91:                             // %if.end.i
	setp.gt.s32 	%p30, %r79, 47;
	@%p30 bra 	$L__BB7_95;
	bra.uni 	$L__BB7_92;
$L__BB7_95:                             // %if.end.i
	setp.eq.s32 	%p31, %r79, 48;
	@%p31 bra 	$L__BB7_155;
// %bb.96:                              // %if.end.i
	setp.eq.s32 	%p32, %r79, 49;
	@%p32 bra 	$L__BB7_156;
// %bb.97:                              // %if.end.i
	setp.eq.s32 	%p33, %r79, 50;
	@%p33 bra 	$L__BB7_98;
	bra.uni 	$L__BB7_166;
$L__BB7_98:                             // %sw.bb269.i
	shl.b32 	%r121, %r3, 10;
	and.b32  	%r122, %r121, 4193280;
	or.b32  	%r123, %r5, %r122;
	or.b32  	%r285, %r123, -1862269984;
	bra.uni 	$L__BB7_166;
$L__BB7_2:                              // %if.end.i
	setp.gt.s32 	%p52, %r79, 16;
	@%p52 bra 	$L__BB7_34;
	bra.uni 	$L__BB7_3;
$L__BB7_34:                             // %if.end.i
	setp.gt.s32 	%p53, %r79, 24;
	@%p53 bra 	$L__BB7_50;
	bra.uni 	$L__BB7_35;
$L__BB7_50:                             // %if.end.i
	setp.gt.s32 	%p54, %r79, 28;
	@%p54 bra 	$L__BB7_58;
	bra.uni 	$L__BB7_51;
$L__BB7_58:                             // %if.end.i
	setp.gt.s32 	%p55, %r79, 30;
	@%p55 bra 	$L__BB7_62;
	bra.uni 	$L__BB7_59;
$L__BB7_62:                             // %if.end.i
	setp.eq.s32 	%p56, %r79, 31;
	@%p56 bra 	$L__BB7_146;
// %bb.63:                              // %if.end.i
	setp.eq.s32 	%p57, %r79, 32;
	@%p57 bra 	$L__BB7_147;
// %bb.64:                              // %if.end.i
	setp.eq.s32 	%p58, %r79, 33;
	@%p58 bra 	$L__BB7_65;
	bra.uni 	$L__BB7_166;
$L__BB7_65:                             // %sw.bb192.i
	shl.b32 	%r163, %r3, 7;
	and.b32  	%r164, %r163, 4193280;
	or.b32  	%r165, %r5, %r164;
	or.b32  	%r285, %r165, -113245216;
	bra.uni 	$L__BB7_166;
$L__BB7_99:                             // %if.end.i
	setp.gt.s32 	%p4, %r79, 58;
	@%p4 bra 	$L__BB7_115;
	bra.uni 	$L__BB7_100;
$L__BB7_115:                            // %if.end.i
	setp.gt.s32 	%p5, %r79, 62;
	@%p5 bra 	$L__BB7_123;
	bra.uni 	$L__BB7_116;
$L__BB7_123:                            // %if.end.i
	setp.gt.s32 	%p6, %r79, 64;
	@%p6 bra 	$L__BB7_127;
	bra.uni 	$L__BB7_124;
$L__BB7_127:                            // %if.end.i
	setp.eq.s32 	%p7, %r79, 65;
	@%p7 bra 	$L__BB7_164;
// %bb.128:                             // %if.end.i
	setp.eq.s32 	%p8, %r79, 66;
	@%p8 bra 	$L__BB7_165;
// %bb.129:                             // %if.end.i
	setp.eq.s32 	%p9, %r79, 67;
	@%p9 bra 	$L__BB7_130;
	bra.uni 	$L__BB7_166;
$L__BB7_130:                            // %sw.bb346.i
	shl.b32 	%r283, %r6, 16;
	or.b32  	%r284, %r283, %r5;
	or.b32  	%r285, %r284, -1442839584;
	bra.uni 	$L__BB7_166;
$L__BB7_3:                              // %if.end.i
	ld.global.u32 	%r4, [%rd6+12];
	setp.gt.s32 	%p77, %r79, 8;
	@%p77 bra 	$L__BB7_19;
// %bb.4:                               // %if.end.i
	setp.gt.s32 	%p89, %r79, 4;
	@%p89 bra 	$L__BB7_12;
// %bb.5:                               // %if.end.i
	setp.gt.s32 	%p95, %r79, 2;
	@%p95 bra 	$L__BB7_9;
// %bb.6:                               // %if.end.i
	setp.eq.s32 	%p98, %r79, 1;
	@%p98 bra 	$L__BB7_131;
// %bb.7:                               // %if.end.i
	setp.eq.s32 	%p99, %r79, 2;
	@%p99 bra 	$L__BB7_8;
	bra.uni 	$L__BB7_166;
$L__BB7_8:                              // %sw.bb22.i
	shr.s32 	%r271, %r3, 31;
	shr.u32 	%r272, %r271, 29;
	add.s32 	%r273, %r3, %r272;
	shl.b32 	%r274, %r273, 12;
	and.b32  	%r275, %r274, 4161536;
	or.b32  	%r285, %r275, -1463780355;
	bra.uni 	$L__BB7_166;
$L__BB7_35:                             // %if.end.i
	setp.gt.s32 	%p66, %r79, 20;
	@%p66 bra 	$L__BB7_43;
// %bb.36:                              // %if.end.i
	setp.gt.s32 	%p72, %r79, 18;
	@%p72 bra 	$L__BB7_40;
// %bb.37:                              // %if.end.i
	setp.eq.s32 	%p75, %r79, 17;
	@%p75 bra 	$L__BB7_139;
// %bb.38:                              // %if.end.i
	setp.eq.s32 	%p76, %r79, 18;
	@%p76 bra 	$L__BB7_39;
	bra.uni 	$L__BB7_166;
$L__BB7_39:                             // %sw.bb116.i
	shl.b32 	%r208, %r7, 16;
	shl.b32 	%r209, %r6, 5;
	or.b32  	%r210, %r208, %r209;
	or.b32  	%r211, %r210, %r5;
	or.b32  	%r285, %r211, -1698684928;
	bra.uni 	$L__BB7_166;
$L__BB7_68:                             // %if.end.i
	setp.gt.s32 	%p41, %r79, 37;
	@%p41 bra 	$L__BB7_76;
// %bb.69:                              // %if.end.i
	setp.gt.s32 	%p47, %r79, 35;
	@%p47 bra 	$L__BB7_73;
// %bb.70:                              // %if.end.i
	setp.eq.s32 	%p50, %r79, 34;
	@%p50 bra 	$L__BB7_148;
// %bb.71:                              // %if.end.i
	setp.eq.s32 	%p51, %r79, 35;
	@%p51 bra 	$L__BB7_72;
	bra.uni 	$L__BB7_166;
$L__BB7_72:                             // %sw.bb202.i
	shl.b32 	%r159, %r6, 5;
	or.b32  	%r160, %r159, %r5;
	or.b32  	%r285, %r160, -117440512;
	bra.uni 	$L__BB7_166;
$L__BB7_100:                            // %if.end.i
	setp.gt.s32 	%p17, %r79, 54;
	@%p17 bra 	$L__BB7_108;
// %bb.101:                             // %if.end.i
	setp.gt.s32 	%p23, %r79, 52;
	@%p23 bra 	$L__BB7_105;
// %bb.102:                             // %if.end.i
	setp.eq.s32 	%p26, %r79, 51;
	@%p26 bra 	$L__BB7_157;
// %bb.103:                             // %if.end.i
	setp.eq.s32 	%p27, %r79, 52;
	@%p27 bra 	$L__BB7_104;
	bra.uni 	$L__BB7_166;
$L__BB7_104:                            // %sw.bb277.i
	shl.b32 	%r118, %r6, 5;
	or.b32  	%r119, %r118, %r5;
	or.b32  	%r285, %r119, -1637416960;
	bra.uni 	$L__BB7_166;
$L__BB7_19:                             // %if.end.i
	setp.gt.s32 	%p78, %r79, 12;
	@%p78 bra 	$L__BB7_27;
// %bb.20:                              // %if.end.i
	setp.gt.s32 	%p84, %r79, 10;
	@%p84 bra 	$L__BB7_24;
// %bb.21:                              // %if.end.i
	setp.eq.s32 	%p87, %r79, 9;
	@%p87 bra 	$L__BB7_135;
// %bb.22:                              // %if.end.i
	setp.eq.s32 	%p88, %r79, 10;
	@%p88 bra 	$L__BB7_23;
	bra.uni 	$L__BB7_166;
$L__BB7_23:                             // %sw.bb65.i
	shl.b32 	%r243, %r7, 16;
	shl.b32 	%r244, %r6, 5;
	or.b32  	%r245, %r243, %r244;
	or.b32  	%r246, %r245, %r5;
	or.b32  	%r285, %r246, -1962934272;
	bra.uni 	$L__BB7_166;
$L__BB7_51:                             // %if.end.i
	setp.gt.s32 	%p61, %r79, 26;
	@%p61 bra 	$L__BB7_55;
// %bb.52:                              // %if.end.i
	setp.eq.s32 	%p64, %r79, 25;
	@%p64 bra 	$L__BB7_143;
// %bb.53:                              // %if.end.i
	setp.eq.s32 	%p65, %r79, 26;
	@%p65 bra 	$L__BB7_54;
	bra.uni 	$L__BB7_166;
$L__BB7_54:                             // %sw.bb155.i
	shl.b32 	%r185, %r3, 5;
	and.b32  	%r186, %r185, 16777184;
	or.b32  	%r187, %r5, %r186;
	or.b32  	%r285, %r187, -1258291200;
	bra.uni 	$L__BB7_166;
$L__BB7_84:                             // %if.end.i
	setp.gt.s32 	%p36, %r79, 43;
	@%p36 bra 	$L__BB7_88;
// %bb.85:                              // %if.end.i
	setp.eq.s32 	%p39, %r79, 42;
	@%p39 bra 	$L__BB7_152;
// %bb.86:                              // %if.end.i
	setp.eq.s32 	%p40, %r79, 43;
	@%p40 bra 	$L__BB7_87;
	bra.uni 	$L__BB7_166;
$L__BB7_87:                             // %sw.bb238.i
	shl.b32 	%r139, %r6, 5;
	or.b32  	%r140, %r139, %r5;
	or.b32  	%r285, %r140, 2038431744;
	bra.uni 	$L__BB7_166;
$L__BB7_116:                            // %if.end.i
	setp.gt.s32 	%p12, %r79, 60;
	@%p12 bra 	$L__BB7_120;
// %bb.117:                             // %if.end.i
	setp.eq.s32 	%p15, %r79, 59;
	@%p15 bra 	$L__BB7_161;
// %bb.118:                             // %if.end.i
	setp.eq.s32 	%p16, %r79, 60;
	@%p16 bra 	$L__BB7_119;
	bra.uni 	$L__BB7_166;
$L__BB7_119:                            // %sw.bb309.i
	shl.b32 	%r102, %r6, 5;
	or.b32  	%r103, %r102, %r5;
	or.b32  	%r285, %r103, -1636302848;
	bra.uni 	$L__BB7_166;
$L__BB7_43:                             // %if.end.i
	setp.gt.s32 	%p67, %r79, 22;
	@%p67 bra 	$L__BB7_47;
// %bb.44:                              // %if.end.i
	setp.eq.s32 	%p70, %r79, 21;
	@%p70 bra 	$L__BB7_141;
// %bb.45:                              // %if.end.i
	setp.eq.s32 	%p71, %r79, 22;
	@%p71 bra 	$L__BB7_46;
	bra.uni 	$L__BB7_166;
$L__BB7_46:                             // %sw.bb137.i
	shl.b32 	%r195, %r3, 12;
	and.b32  	%r196, %r195, 2093056;
	or.b32  	%r197, %r5, %r196;
	or.b32  	%r285, %r197, -134216800;
	bra.uni 	$L__BB7_166;
$L__BB7_76:                             // %if.end.i
	setp.gt.s32 	%p42, %r79, 39;
	@%p42 bra 	$L__BB7_80;
// %bb.77:                              // %if.end.i
	setp.eq.s32 	%p45, %r79, 38;
	@%p45 bra 	$L__BB7_150;
// %bb.78:                              // %if.end.i
	setp.eq.s32 	%p46, %r79, 39;
	@%p46 bra 	$L__BB7_79;
	bra.uni 	$L__BB7_166;
$L__BB7_79:                             // %sw.bb218.i
	shl.b32 	%r149, %r7, 16;
	shl.b32 	%r150, %r6, 5;
	or.b32  	%r151, %r149, %r150;
	or.b32  	%r152, %r151, %r5;
	or.b32  	%r285, %r152, -1698691072;
	bra.uni 	$L__BB7_166;
$L__BB7_108:                            // %if.end.i
	setp.gt.s32 	%p18, %r79, 56;
	@%p18 bra 	$L__BB7_112;
// %bb.109:                             // %if.end.i
	setp.eq.s32 	%p21, %r79, 55;
	@%p21 bra 	$L__BB7_159;
// %bb.110:                             // %if.end.i
	setp.eq.s32 	%p22, %r79, 56;
	@%p22 bra 	$L__BB7_111;
	bra.uni 	$L__BB7_166;
$L__BB7_111:                            // %sw.bb293.i
	shl.b32 	%r110, %r6, 5;
	or.b32  	%r111, %r110, %r5;
	or.b32  	%r285, %r111, 505593856;
	bra.uni 	$L__BB7_166;
$L__BB7_12:                             // %if.end.i
	setp.gt.s32 	%p90, %r79, 6;
	@%p90 bra 	$L__BB7_16;
// %bb.13:                              // %if.end.i
	setp.eq.s32 	%p93, %r79, 5;
	@%p93 bra 	$L__BB7_133;
// %bb.14:                              // %if.end.i
	setp.eq.s32 	%p94, %r79, 6;
	@%p94 bra 	$L__BB7_15;
	bra.uni 	$L__BB7_166;
$L__BB7_15:                             // %sw.bb40.i
	mov.b32 	%r285, -698416192;
	bra.uni 	$L__BB7_166;
$L__BB7_27:                             // %if.end.i
	setp.gt.s32 	%p79, %r79, 14;
	@%p79 bra 	$L__BB7_31;
// %bb.28:                              // %if.end.i
	setp.eq.s32 	%p82, %r79, 13;
	@%p82 bra 	$L__BB7_137;
// %bb.29:                              // %if.end.i
	setp.eq.s32 	%p83, %r79, 14;
	@%p83 bra 	$L__BB7_30;
	bra.uni 	$L__BB7_166;
$L__BB7_30:                             // %sw.bb89.i
	shl.b32 	%r224, %r7, 16;
	shl.b32 	%r225, %r4, 10;
	and.b32  	%r226, %r225, 31744;
	or.b32  	%r227, %r226, %r224;
	shl.b32 	%r228, %r6, 5;
	or.b32  	%r229, %r227, %r228;
	or.b32  	%r230, %r229, %r5;
	or.b32  	%r285, %r230, -1694466048;
	bra.uni 	$L__BB7_166;
$L__BB7_55:                             // %if.end.i
	setp.eq.s32 	%p62, %r79, 27;
	@%p62 bra 	$L__BB7_144;
// %bb.56:                              // %if.end.i
	setp.eq.s32 	%p63, %r79, 28;
	@%p63 bra 	$L__BB7_57;
	bra.uni 	$L__BB7_166;
$L__BB7_57:                             // %sw.bb163.i
	or.b32  	%r285, %r5, -1879048192;
	bra.uni 	$L__BB7_166;
$L__BB7_88:                             // %if.end.i
	setp.eq.s32 	%p37, %r79, 44;
	@%p37 bra 	$L__BB7_153;
// %bb.89:                              // %if.end.i
	setp.eq.s32 	%p38, %r79, 45;
	@%p38 bra 	$L__BB7_90;
	bra.uni 	$L__BB7_166;
$L__BB7_90:                             // %sw.bb246.i
	shl.b32 	%r135, %r6, 5;
	or.b32  	%r136, %r135, %r5;
	or.b32  	%r285, %r136, 2030043136;
	bra.uni 	$L__BB7_166;
$L__BB7_120:                            // %if.end.i
	setp.eq.s32 	%p13, %r79, 61;
	@%p13 bra 	$L__BB7_162;
// %bb.121:                             // %if.end.i
	setp.eq.s32 	%p14, %r79, 62;
	@%p14 bra 	$L__BB7_122;
	bra.uni 	$L__BB7_166;
$L__BB7_122:                            // %sw.bb319.i
	shl.b32 	%r94, %r7, 16;
	shl.b32 	%r95, %r6, 5;
	or.b32  	%r96, %r94, %r95;
	or.b32  	%r97, %r96, %r5;
	or.b32  	%r285, %r97, 509622272;
	bra.uni 	$L__BB7_166;
$L__BB7_40:                             // %if.end.i
	setp.eq.s32 	%p73, %r79, 19;
	@%p73 bra 	$L__BB7_140;
// %bb.41:                              // %if.end.i
	setp.eq.s32 	%p74, %r79, 20;
	@%p74 bra 	$L__BB7_42;
	bra.uni 	$L__BB7_166;
$L__BB7_42:                             // %sw.bb128.i
	shl.b32 	%r201, %r7, 16;
	shl.b32 	%r202, %r6, 5;
	or.b32  	%r203, %r201, %r202;
	or.b32  	%r285, %r203, -352321505;
	bra.uni 	$L__BB7_166;
$L__BB7_47:                             // %if.end.i
	setp.eq.s32 	%p68, %r79, 23;
	@%p68 bra 	$L__BB7_142;
// %bb.48:                              // %if.end.i
	setp.eq.s32 	%p69, %r79, 24;
	@%p69 bra 	$L__BB7_49;
	bra.uni 	$L__BB7_166;
$L__BB7_49:                             // %sw.bb147.i
	and.b32  	%r191, %r3, 67108863;
	or.b32  	%r285, %r191, 335544320;
	bra.uni 	$L__BB7_166;
$L__BB7_73:                             // %if.end.i
	setp.eq.s32 	%p48, %r79, 36;
	@%p48 bra 	$L__BB7_149;
// %bb.74:                              // %if.end.i
	setp.eq.s32 	%p49, %r79, 37;
	@%p49 bra 	$L__BB7_75;
	bra.uni 	$L__BB7_166;
$L__BB7_75:                             // %sw.bb210.i
	shl.b32 	%r155, %r6, 5;
	or.b32  	%r156, %r155, %r5;
	or.b32  	%r285, %r156, 956301312;
	bra.uni 	$L__BB7_166;
$L__BB7_105:                            // %if.end.i
	setp.eq.s32 	%p24, %r79, 53;
	@%p24 bra 	$L__BB7_158;
// %bb.106:                             // %if.end.i
	setp.eq.s32 	%p25, %r79, 54;
	@%p25 bra 	$L__BB7_107;
	bra.uni 	$L__BB7_166;
$L__BB7_107:                            // %sw.bb285.i
	shl.b32 	%r114, %r6, 5;
	or.b32  	%r115, %r114, %r5;
	or.b32  	%r285, %r115, 505872384;
	bra.uni 	$L__BB7_166;
$L__BB7_80:                             // %if.end.i
	setp.eq.s32 	%p43, %r79, 40;
	@%p43 bra 	$L__BB7_151;
// %bb.81:                              // %if.end.i
	setp.eq.s32 	%p44, %r79, 41;
	@%p44 bra 	$L__BB7_82;
	bra.uni 	$L__BB7_166;
$L__BB7_82:                             // %sw.bb230.i
	shl.b32 	%r143, %r6, 16;
	or.b32  	%r144, %r143, %r5;
	or.b32  	%r285, %r144, 704644064;
	bra.uni 	$L__BB7_166;
$L__BB7_112:                            // %if.end.i
	setp.eq.s32 	%p19, %r79, 57;
	@%p19 bra 	$L__BB7_160;
// %bb.113:                             // %if.end.i
	setp.eq.s32 	%p20, %r79, 58;
	@%p20 bra 	$L__BB7_114;
	bra.uni 	$L__BB7_166;
$L__BB7_114:                            // %sw.bb301.i
	shl.b32 	%r106, %r6, 5;
	or.b32  	%r107, %r106, %r5;
	or.b32  	%r285, %r107, -1637744640;
	bra.uni 	$L__BB7_166;
$L__BB7_59:                             // %if.end.i
	setp.eq.s32 	%p59, %r79, 29;
	@%p59 bra 	$L__BB7_145;
// %bb.60:                              // %if.end.i
	setp.eq.s32 	%p60, %r79, 30;
	@%p60 bra 	$L__BB7_61;
	bra.uni 	$L__BB7_166;
$L__BB7_61:                             // %sw.bb172.i
	shl.b32 	%r174, %r3, 10;
	and.b32  	%r175, %r174, 4193280;
	shl.b32 	%r176, %r6, 5;
	or.b32  	%r177, %r175, %r176;
	or.b32  	%r178, %r177, %r5;
	or.b32  	%r285, %r178, -113246208;
	bra.uni 	$L__BB7_166;
$L__BB7_9:                              // %if.end.i
	setp.eq.s32 	%p96, %r79, 3;
	@%p96 bra 	$L__BB7_132;
// %bb.10:                              // %if.end.i
	setp.eq.s32 	%p97, %r79, 4;
	@%p97 bra 	$L__BB7_11;
	bra.uni 	$L__BB7_166;
$L__BB7_11:                             // %sw.bb32.i
	shl.b32 	%r268, %r3, 10;
	and.b32  	%r269, %r268, 4193280;
	or.b32  	%r285, %r269, -788528129;
	bra.uni 	$L__BB7_166;
$L__BB7_24:                             // %if.end.i
	setp.eq.s32 	%p85, %r79, 11;
	@%p85 bra 	$L__BB7_136;
// %bb.25:                              // %if.end.i
	setp.eq.s32 	%p86, %r79, 12;
	@%p86 bra 	$L__BB7_26;
	bra.uni 	$L__BB7_166;
$L__BB7_26:                             // %sw.bb77.i
	shl.b32 	%r235, %r7, 16;
	shl.b32 	%r236, %r6, 5;
	or.b32  	%r237, %r235, %r236;
	or.b32  	%r238, %r237, %r5;
	or.b32  	%r285, %r238, -1694467072;
	bra.uni 	$L__BB7_166;
$L__BB7_16:                             // %if.end.i
	setp.eq.s32 	%p91, %r79, 7;
	@%p91 bra 	$L__BB7_134;
// %bb.17:                              // %if.end.i
	setp.eq.s32 	%p92, %r79, 8;
	@%p92 bra 	$L__BB7_18;
	bra.uni 	$L__BB7_166;
$L__BB7_18:                             // %sw.bb49.i
	shl.b32 	%r253, %r4, 21;
	and.b32  	%r254, %r253, 6291456;
	shl.b32 	%r255, %r3, 5;
	and.b32  	%r256, %r255, 2097120;
	or.b32  	%r257, %r256, %r254;
	or.b32  	%r258, %r257, %r5;
	or.b32  	%r285, %r258, -226492416;
	bra.uni 	$L__BB7_166;
$L__BB7_31:                             // %if.end.i
	setp.eq.s32 	%p80, %r79, 15;
	@%p80 bra 	$L__BB7_138;
// %bb.32:                              // %if.end.i
	setp.eq.s32 	%p81, %r79, 16;
	@%p81 bra 	$L__BB7_33;
	bra.uni 	$L__BB7_166;
$L__BB7_33:                             // %sw.bb104.i
	shl.b32 	%r216, %r7, 16;
	shl.b32 	%r217, %r6, 5;
	or.b32  	%r218, %r216, %r217;
	or.b32  	%r219, %r218, %r5;
	or.b32  	%r285, %r219, -1442840576;
	bra.uni 	$L__BB7_166;
$L__BB7_92:                             // %if.end.i
	setp.eq.s32 	%p34, %r79, 46;
	@%p34 bra 	$L__BB7_154;
// %bb.93:                              // %if.end.i
	setp.eq.s32 	%p35, %r79, 47;
	@%p35 bra 	$L__BB7_94;
	bra.uni 	$L__BB7_166;
$L__BB7_94:                             // %sw.bb254.i
	shl.b32 	%r131, %r6, 5;
	or.b32  	%r132, %r131, %r5;
	or.b32  	%r285, %r132, -1186988032;
	bra.uni 	$L__BB7_166;
$L__BB7_124:                            // %if.end.i
	setp.eq.s32 	%p10, %r79, 63;
	@%p10 bra 	$L__BB7_163;
// %bb.125:                             // %if.end.i
	setp.eq.s32 	%p11, %r79, 64;
	@%p11 bra 	$L__BB7_126;
	bra.uni 	$L__BB7_166;
$L__BB7_126:                            // %sw.bb331.i
	shl.b32 	%r86, %r7, 16;
	shl.b32 	%r87, %r6, 5;
	or.b32  	%r88, %r86, %r87;
	or.b32  	%r89, %r88, %r5;
	or.b32  	%r285, %r89, 509614080;
	bra.uni 	$L__BB7_166;
$L__BB7_147:                            // %sw.bb186.i
	shl.b32 	%r166, %r3, 7;
	and.b32  	%r167, %r166, 4193280;
	or.b32  	%r168, %r5, %r167;
	or.b32  	%r285, %r168, -117439520;
	bra.uni 	$L__BB7_166;
$L__BB7_156:                            // %sw.bb262.i
	shl.b32 	%r124, %r3, 10;
	and.b32  	%r125, %r124, 4193280;
	shl.b32 	%r126, %r6, 5;
	or.b32  	%r127, %r125, %r126;
	or.b32  	%r128, %r127, %r5;
	or.b32  	%r285, %r128, -1182793728;
	bra.uni 	$L__BB7_166;
$L__BB7_165:                            // %sw.bb342.i
	shl.b32 	%r81, %r6, 5;
	or.b32  	%r82, %r81, %r5;
	or.b32  	%r285, %r82, 509689856;
	bra.uni 	$L__BB7_166;
$L__BB7_146:                            // %sw.bb179.i
	shl.b32 	%r169, %r3, 10;
	and.b32  	%r170, %r169, 4193280;
	shl.b32 	%r171, %r6, 5;
	or.b32  	%r172, %r170, %r171;
	or.b32  	%r173, %r172, %r5;
	or.b32  	%r285, %r173, -1862270976;
	bra.uni 	$L__BB7_166;
$L__BB7_143:                            // %sw.bb150.i
	shl.b32 	%r188, %r3, 5;
	and.b32  	%r189, %r188, 16777184;
	or.b32  	%r190, %r5, %r189;
	or.b32  	%r285, %r190, -1275068416;
	bra.uni 	$L__BB7_166;
$L__BB7_144:                            // %sw.bb160.i
	and.b32  	%r184, %r3, 67108863;
	or.b32  	%r285, %r184, -1811939328;
	bra.uni 	$L__BB7_166;
$L__BB7_155:                            // %sw.bb258.i
	shl.b32 	%r129, %r6, 5;
	or.b32  	%r130, %r129, %r5;
	or.b32  	%r285, %r130, -1191182336;
	bra.uni 	$L__BB7_166;
$L__BB7_164:                            // %sw.bb337.i
	shl.b32 	%r83, %r7, 16;
	shl.b32 	%r84, %r6, 5;
	or.b32  	%r85, %r83, %r84;
	or.b32  	%r285, %r85, 509616128;
	bra.uni 	$L__BB7_166;
$L__BB7_152:                            // %sw.bb234.i
	shl.b32 	%r141, %r6, 5;
	or.b32  	%r142, %r141, %r5;
	or.b32  	%r285, %r142, 960495616;
	bra.uni 	$L__BB7_166;
$L__BB7_161:                            // %sw.bb305.i
	shl.b32 	%r104, %r6, 5;
	or.b32  	%r105, %r104, %r5;
	or.b32  	%r285, %r105, -1637679104;
	bra.uni 	$L__BB7_166;
$L__BB7_153:                            // %sw.bb242.i
	shl.b32 	%r137, %r6, 5;
	or.b32  	%r138, %r137, %r5;
	or.b32  	%r285, %r138, 2034237440;
	bra.uni 	$L__BB7_166;
$L__BB7_162:                            // %sw.bb313.i
	shl.b32 	%r98, %r7, 16;
	shl.b32 	%r99, %r6, 5;
	or.b32  	%r100, %r98, %r99;
	or.b32  	%r101, %r100, %r5;
	or.b32  	%r285, %r101, 509618176;
	bra.uni 	$L__BB7_166;
$L__BB7_139:                            // %sw.bb110.i
	shl.b32 	%r212, %r7, 16;
	shl.b32 	%r213, %r6, 5;
	or.b32  	%r214, %r212, %r213;
	or.b32  	%r215, %r214, %r5;
	or.b32  	%r285, %r215, -905969664;
	bra.uni 	$L__BB7_166;
$L__BB7_141:                            // %sw.bb133.i
	shr.u32 	%r198, %r2, 12;
	and.b32  	%r199, %r198, 61440;
	or.b32  	%r200, %r199, %r5;
	xor.b32  	%r285, %r200, -1700849696;
	bra.uni 	$L__BB7_166;
$L__BB7_140:                            // %sw.bb122.i
	shl.b32 	%r204, %r7, 16;
	shl.b32 	%r205, %r6, 5;
	or.b32  	%r206, %r204, %r205;
	or.b32  	%r207, %r206, %r5;
	or.b32  	%r285, %r207, -1698682880;
	bra.uni 	$L__BB7_166;
$L__BB7_142:                            // %sw.bb142.i
	shl.b32 	%r192, %r3, 12;
	and.b32  	%r193, %r192, 2093056;
	or.b32  	%r194, %r5, %r193;
	or.b32  	%r285, %r194, -130022496;
	bra.uni 	$L__BB7_166;
$L__BB7_148:                            // %sw.bb198.i
	shl.b32 	%r161, %r6, 5;
	or.b32  	%r162, %r161, %r5;
	or.b32  	%r285, %r162, -113246208;
	bra.uni 	$L__BB7_166;
$L__BB7_157:                            // %sw.bb274.i
	shl.b32 	%r120, %r6, 5;
	or.b32  	%r285, %r120, -700514304;
	bra.uni 	$L__BB7_166;
$L__BB7_150:                            // %sw.bb214.i
	shl.b32 	%r153, %r6, 5;
	or.b32  	%r154, %r153, %r5;
	or.b32  	%r285, %r154, -1824490496;
	bra.uni 	$L__BB7_166;
$L__BB7_159:                            // %sw.bb289.i
	shl.b32 	%r112, %r6, 5;
	or.b32  	%r113, %r112, %r5;
	or.b32  	%r285, %r113, 505806848;
	bra.uni 	$L__BB7_166;
$L__BB7_149:                            // %sw.bb206.i
	shl.b32 	%r157, %r6, 5;
	or.b32  	%r158, %r157, %r5;
	or.b32  	%r285, %r158, 964689920;
	bra.uni 	$L__BB7_166;
$L__BB7_158:                            // %sw.bb281.i
	shl.b32 	%r116, %r6, 5;
	or.b32  	%r117, %r116, %r5;
	or.b32  	%r285, %r117, -1637482496;
	bra.uni 	$L__BB7_166;
$L__BB7_151:                            // %sw.bb224.i
	shl.b32 	%r145, %r7, 16;
	shl.b32 	%r146, %r6, 5;
	or.b32  	%r147, %r145, %r146;
	or.b32  	%r148, %r147, %r5;
	or.b32  	%r285, %r148, -1698683904;
	bra.uni 	$L__BB7_166;
$L__BB7_160:                            // %sw.bb297.i
	shl.b32 	%r108, %r6, 5;
	or.b32  	%r109, %r108, %r5;
	or.b32  	%r285, %r109, 509755392;
	bra.uni 	$L__BB7_166;
$L__BB7_145:                            // %sw.bb165.i
	shl.b32 	%r179, %r3, 10;
	and.b32  	%r180, %r179, 4193280;
	shl.b32 	%r181, %r6, 5;
	or.b32  	%r182, %r180, %r181;
	or.b32  	%r183, %r182, %r5;
	or.b32  	%r285, %r183, -1862270976;
	bra.uni 	$L__BB7_166;
$L__BB7_131:                            // %sw.bb17.i
	shr.s32 	%r276, %r3, 31;
	shr.u32 	%r277, %r276, 29;
	add.s32 	%r278, %r3, %r277;
	shr.u32 	%r279, %r278, 3;
	neg.s32 	%r280, %r279;
	shl.b32 	%r281, %r280, 15;
	and.b32  	%r282, %r281, 4161536;
	or.b32  	%r285, %r282, -1451197443;
	bra.uni 	$L__BB7_166;
$L__BB7_135:                            // %sw.bb57.i
	shl.b32 	%r247, %r4, 21;
	and.b32  	%r248, %r247, 6291456;
	shl.b32 	%r249, %r3, 5;
	and.b32  	%r250, %r249, 2097120;
	or.b32  	%r251, %r250, %r248;
	or.b32  	%r252, %r251, %r5;
	or.b32  	%r285, %r252, -1837105152;
	bra.uni 	$L__BB7_166;
$L__BB7_133:                            // %sw.bb36.i
	shl.b32 	%r266, %r3, 10;
	and.b32  	%r267, %r266, 4193280;
	or.b32  	%r285, %r267, -1862269953;
	bra.uni 	$L__BB7_166;
$L__BB7_137:                            // %sw.bb83.i
	shl.b32 	%r231, %r7, 16;
	shl.b32 	%r232, %r6, 5;
	or.b32  	%r233, %r231, %r232;
	or.b32  	%r234, %r233, %r5;
	or.b32  	%r285, %r234, -1698690048;
	bra.uni 	$L__BB7_166;
$L__BB7_132:                            // %sw.bb31.i
	mov.b32 	%r285, -1862269955;
	bra.uni 	$L__BB7_166;
$L__BB7_136:                            // %sw.bb71.i
	shl.b32 	%r239, %r7, 16;
	shl.b32 	%r240, %r6, 5;
	or.b32  	%r241, %r239, %r240;
	or.b32  	%r242, %r241, %r5;
	or.b32  	%r285, %r242, -889192448;
	bra.uni 	$L__BB7_166;
$L__BB7_134:                            // %sw.bb41.i
	shl.b32 	%r259, %r4, 21;
	and.b32  	%r260, %r259, 6291456;
	shl.b32 	%r261, %r3, 5;
	and.b32  	%r262, %r261, 2097120;
	or.b32  	%r263, %r262, %r260;
	or.b32  	%r264, %r263, %r5;
	or.b32  	%r285, %r264, -763363328;
	bra.uni 	$L__BB7_166;
$L__BB7_138:                            // %sw.bb98.i
	shl.b32 	%r220, %r7, 16;
	shl.b32 	%r221, %r6, 5;
	or.b32  	%r222, %r220, %r221;
	or.b32  	%r223, %r222, %r5;
	or.b32  	%r285, %r223, -1979711488;
	bra.uni 	$L__BB7_166;
$L__BB7_154:                            // %sw.bb250.i
	shl.b32 	%r133, %r6, 5;
	or.b32  	%r134, %r133, %r5;
	or.b32  	%r285, %r134, -1182793728;
	bra.uni 	$L__BB7_166;
$L__BB7_163:                            // %sw.bb325.i
	shl.b32 	%r90, %r7, 16;
	shl.b32 	%r91, %r6, 5;
	or.b32  	%r92, %r90, %r91;
	or.b32  	%r93, %r92, %r5;
	or.b32  	%r285, %r93, 509609984;
$L__BB7_166:                            // %sw.epilog.i
	mul.wide.u32 	%rd7, %r1, 4;
	add.s64 	%rd8, %rd1, %rd7;
	st.global.u32 	[%rd8], %r285;
$L__BB7_167:                            // %kern_aarch64_encode.exit
	ret;
                                        // -- End function
}

.visible .entry gpu_macho_reloc_remap(
	.param .u64 gpu_macho_reloc_remap_param_0,
	.param .u32 gpu_macho_reloc_remap_param_1,
	.param .u64 gpu_macho_reloc_remap_param_2,
	.param .u64 gpu_macho_reloc_remap_param_3
)
{
	.reg .pred 	%p<5>;
	.reg .b32 	%r<34>;
	.reg .b64 	%rd<18>;

// %bb.0:
	ld.param.u32 	%r9, [gpu_macho_reloc_remap_param_1];
	mov.u32 	%r10, %ctaid.x;
	mov.u32 	%r11, %ntid.x;
	mov.u32 	%r12, %tid.x;
	mad.lo.s32 	%r1, %r10, %r11, %r12;
	setp.ge.u32 	%p1, %r1, %r9;
	@%p1 bra 	$L__BB_RELOC_7;
// %bb.1:
	ld.param.u64 	%rd5, [gpu_macho_reloc_remap_param_0];
	ld.param.u64 	%rd6, [gpu_macho_reloc_remap_param_3];
	cvta.to.global.u64 	%rd1, %rd6;
	cvta.to.global.u64 	%rd3, %rd5;
	shl.b32 	%r13, %r1, 2;
	mul.wide.u32 	%rd8, %r13, 4;
	add.s64 	%rd9, %rd3, %rd8;
	ld.global.u32 	%r14, [%rd9];
	ld.global.u32 	%r2, [%rd9+4];
	ld.global.u32 	%r15, [%rd9+8];
	ld.global.u32 	%rd4, [%rd9+12];
	add.s32 	%r3, %r15, %r14;
	and.b32  	%r4, %r2, 16777215;
	and.b32  	%r16, %r2, -268435456;
	setp.ne.s32 	%p2, %r16, -1610612736;
	@%p2 bra 	$L__BB_RELOC_3;
// %bb.2:
	cvt.u32.u64 	%r28, %rd4;
	and.b32  	%r29, %r28, 16777215;
	setp.lt.s32 	%p4, %r28, 0;
	selp.b32 	%r33, %r29, %r4, %p4;
	bra.uni 	$L__BB_RELOC_6;
$L__BB_RELOC_3:
	ld.param.u64 	%rd7, [gpu_macho_reloc_remap_param_2];
	cvta.to.global.u64 	%rd2, %rd7;
	and.b32  	%r17, %r2, 134217728;
	setp.eq.s32 	%p3, %r17, 0;
	@%p3 bra 	$L__BB_RELOC_5;
	bra.uni 	$L__BB_RELOC_4;
$L__BB_RELOC_5:
	cvt.u32.u64 	%r22, %rd4;
	shl.b64 	%rd12, %rd4, 2;
	add.s64 	%rd13, %rd2, %rd12;
	ld.global.u32 	%r23, [%rd13];
	add.s32 	%r24, %r4, %r22;
	add.s32 	%r25, %r24, %r23;
	add.s32 	%r26, %r25, 1;
	mul.wide.u32 	%rd14, %r26, 4;
	add.s64 	%rd15, %rd2, %rd14;
	ld.global.u32 	%r27, [%rd15];
	and.b32  	%r33, %r27, 16777215;
	bra.uni 	$L__BB_RELOC_6;
$L__BB_RELOC_4:
	cvt.u32.u64 	%r18, %rd4;
	add.s32 	%r19, %r4, %r18;
	add.s32 	%r20, %r19, 1;
	mul.wide.u32 	%rd10, %r20, 4;
	add.s64 	%rd11, %rd2, %rd10;
	ld.global.u32 	%r21, [%rd11];
	and.b32  	%r33, %r21, 16777215;
$L__BB_RELOC_6:
	and.b32  	%r30, %r2, -16777216;
	or.b32  	%r31, %r33, %r30;
	shl.b32 	%r32, %r1, 1;
	mul.wide.u32 	%rd16, %r32, 4;
	add.s64 	%rd17, %rd1, %rd16;
	st.global.u32 	[%rd17], %r3;
	st.global.u32 	[%rd17+4], %r31;
$L__BB_RELOC_7:
	ret;
                                        // -- End function
}
"####, "\0");

pub const SPIRV_DFA_MONOID: &[u32] = &[
    0x07230203, 0x00010000, 0x00000000, 0x000001c4, 0x00000000, 0x00020011, 0x00000001, 0x0003000e,
    0x00000000, 0x00000001, 0x0006000f, 0x00000005, 0x00000015, 0x6e69616d, 0x00000000, 0x00000009,
    0x00060010, 0x00000015, 0x00000011, 0x00000040, 0x00000001, 0x00000001, 0x00040047, 0x00000009,
    0x0000000b, 0x0000001c, 0x00040047, 0x0000000a, 0x00000006, 0x00000004, 0x00030047, 0x0000000c,
    0x00000003, 0x00050048, 0x0000000c, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x0000000e,
    0x00000022, 0x00000000, 0x00040047, 0x0000000e, 0x00000021, 0x00000000, 0x00030047, 0x0000000f,
    0x00000003, 0x00050048, 0x0000000f, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000011,
    0x00000022, 0x00000000, 0x00040047, 0x00000011, 0x00000021, 0x00000001, 0x00030047, 0x00000012,
    0x00000003, 0x00050048, 0x00000012, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000014,
    0x00000022, 0x00000000, 0x00040047, 0x00000014, 0x00000021, 0x00000002, 0x00020013, 0x00000001,
    0x00020014, 0x00000002, 0x00040015, 0x00000003, 0x00000020, 0x00000000, 0x00030021, 0x00000004,
    0x00000001, 0x00040020, 0x00000005, 0x00000007, 0x00000003, 0x00040017, 0x00000006, 0x00000003,
    0x00000003, 0x00040020, 0x00000007, 0x00000001, 0x00000006, 0x00040020, 0x00000008, 0x00000001,
    0x00000003, 0x0003001d, 0x0000000a, 0x00000003, 0x00040020, 0x0000000b, 0x00000002, 0x00000003,
    0x0003001e, 0x0000000c, 0x0000000a, 0x00040020, 0x0000000d, 0x00000002, 0x0000000c, 0x0003001e,
    0x0000000f, 0x0000000a, 0x00040020, 0x00000010, 0x00000002, 0x0000000f, 0x0003001e, 0x00000012,
    0x0000000a, 0x00040020, 0x00000013, 0x00000002, 0x00000012, 0x0004002b, 0x00000003, 0x00000017,
    0x00000000, 0x0004002b, 0x00000003, 0x0000001c, 0x00000001, 0x0004002b, 0x00000003, 0x00000022,
    0x00000040, 0x0004002b, 0x00000003, 0x00000028, 0x76543210, 0x0004002b, 0x00000003, 0x0000002a,
    0x00000008, 0x0004002b, 0x00000003, 0x00000032, 0x00000002, 0x0004002b, 0x00000003, 0x00000036,
    0x00000003, 0x0004002b, 0x00000003, 0x0000003a, 0x000000ff, 0x0004002b, 0x00000003, 0x0000003e,
    0x0000000f, 0x0004002b, 0x00000003, 0x00000040, 0x0000002f, 0x0004002b, 0x00000003, 0x00000042,
    0x0000002a, 0x0004002b, 0x00000003, 0x00000044, 0x00000022, 0x0004002b, 0x00000003, 0x00000046,
    0x00000027, 0x0004002b, 0x00000003, 0x00000048, 0x0000000a, 0x0004002b, 0x00000003, 0x0000004a,
    0x0000005c, 0x0004002b, 0x00000003, 0x0000004c, 0x00000005, 0x0004002b, 0x00000003, 0x0000004d,
    0x00000007, 0x0004002b, 0x00000003, 0x00000056, 0x00000004, 0x0004002b, 0x00000003, 0x0000005a,
    0x00000006, 0x0004002b, 0x00000003, 0x000000c3, 0x0000000c, 0x0004002b, 0x00000003, 0x000000ed,
    0x00000010, 0x0004002b, 0x00000003, 0x00000117, 0x00000014, 0x0004002b, 0x00000003, 0x00000141,
    0x00000018, 0x0004002b, 0x00000003, 0x0000016b, 0x0000001c, 0x0004003b, 0x00000007, 0x00000009,
    0x00000001, 0x0004003b, 0x0000000d, 0x0000000e, 0x00000002, 0x0004003b, 0x00000010, 0x00000011,
    0x00000002, 0x0004003b, 0x00000013, 0x00000014, 0x00000002, 0x00050036, 0x00000001, 0x00000015,
    0x00000000, 0x00000004, 0x000200f8, 0x00000016, 0x0004003b, 0x00000005, 0x00000027, 0x00000007,
    0x0004003b, 0x00000005, 0x00000029, 0x00000007, 0x0004003b, 0x00000005, 0x0000002b, 0x00000007,
    0x00050041, 0x00000008, 0x00000018, 0x00000009, 0x00000017, 0x0004003d, 0x00000003, 0x00000019,
    0x00000018, 0x00060041, 0x0000000b, 0x0000001a, 0x0000000e, 0x00000017, 0x00000017, 0x0004003d,
    0x00000003, 0x0000001b, 0x0000001a, 0x00060041, 0x0000000b, 0x0000001d, 0x0000000e, 0x00000017,
    0x0000001c, 0x0004003d, 0x00000003, 0x0000001e, 0x0000001d, 0x000500ae, 0x00000002, 0x0000001f,
    0x00000019, 0x0000001e, 0x000300f7, 0x00000021, 0x00000000, 0x000400fa, 0x0000001f, 0x00000020,
    0x00000021, 0x000200f8, 0x00000020, 0x000100fd, 0x000200f8, 0x00000021, 0x00050084, 0x00000003,
    0x00000023, 0x00000019, 0x00000022, 0x00050080, 0x00000003, 0x00000024, 0x00000023, 0x00000022,
    0x000500ac, 0x00000002, 0x00000025, 0x00000024, 0x0000001b, 0x000600a9, 0x00000003, 0x00000026,
    0x00000025, 0x0000001b, 0x00000024, 0x0003003e, 0x00000027, 0x00000028, 0x0003003e, 0x00000029,
    0x0000002a, 0x0003003e, 0x0000002b, 0x00000023, 0x000200f9, 0x0000002c, 0x000200f8, 0x0000002c,
    0x0004003d, 0x00000003, 0x00000030, 0x0000002b, 0x000500b0, 0x00000002, 0x00000031, 0x00000030,
    0x00000026, 0x000400f6, 0x0000002f, 0x0000002e, 0x00000000, 0x000400fa, 0x00000031, 0x0000002d,
    0x0000002f, 0x000200f8, 0x0000002d, 0x000500c2, 0x00000003, 0x00000033, 0x00000030, 0x00000032,
    0x00060041, 0x0000000b, 0x00000034, 0x00000011, 0x00000017, 0x00000033, 0x0004003d, 0x00000003,
    0x00000035, 0x00000034, 0x000500c7, 0x00000003, 0x00000037, 0x00000030, 0x00000036, 0x00050084,
    0x00000003, 0x00000038, 0x00000037, 0x0000002a, 0x000500c2, 0x00000003, 0x00000039, 0x00000035,
    0x00000038, 0x000500c7, 0x00000003, 0x0000003b, 0x00000039, 0x0000003a, 0x0004003d, 0x00000003,
    0x0000003c, 0x00000027, 0x000500c2, 0x00000003, 0x0000003d, 0x0000003c, 0x00000017, 0x000500c7,
    0x00000003, 0x0000003f, 0x0000003d, 0x0000003e, 0x000500aa, 0x00000002, 0x00000041, 0x0000003b,
    0x00000040, 0x000500aa, 0x00000002, 0x00000043, 0x0000003b, 0x00000042, 0x000500aa, 0x00000002,
    0x00000045, 0x0000003b, 0x00000044, 0x000500aa, 0x00000002, 0x00000047, 0x0000003b, 0x00000046,
    0x000500aa, 0x00000002, 0x00000049, 0x0000003b, 0x00000048, 0x000500aa, 0x00000002, 0x0000004b,
    0x0000003b, 0x0000004a, 0x000600a9, 0x00000003, 0x0000004e, 0x00000047, 0x0000004d, 0x00000017,
    0x000600a9, 0x00000003, 0x0000004f, 0x00000045, 0x0000004c, 0x0000004e, 0x000600a9, 0x00000003,
    0x00000050, 0x00000041, 0x0000001c, 0x0000004f, 0x000600a9, 0x00000003, 0x00000051, 0x00000047,
    0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x00000052, 0x00000045, 0x0000004c, 0x00000051,
    0x000600a9, 0x00000003, 0x00000053, 0x00000043, 0x00000036, 0x00000052, 0x000600a9, 0x00000003,
    0x00000054, 0x00000041, 0x00000032, 0x00000053, 0x000600a9, 0x00000003, 0x00000055, 0x00000049,
    0x00000017, 0x00000032, 0x000600a9, 0x00000003, 0x00000057, 0x00000043, 0x00000056, 0x00000036,
    0x000600a9, 0x00000003, 0x00000058, 0x00000043, 0x00000056, 0x00000036, 0x000600a9, 0x00000003,
    0x00000059, 0x00000041, 0x00000017, 0x00000058, 0x000600a9, 0x00000003, 0x0000005b, 0x00000045,
    0x00000017, 0x0000004c, 0x000600a9, 0x00000003, 0x0000005c, 0x0000004b, 0x0000005a, 0x0000005b,
    0x000600a9, 0x00000003, 0x0000005d, 0x00000047, 0x00000017, 0x0000004d, 0x000600a9, 0x00000003,
    0x0000005e, 0x0000004b, 0x0000002a, 0x0000005d, 0x000500aa, 0x00000002, 0x0000005f, 0x0000003f,
    0x0000004d, 0x000600a9, 0x00000003, 0x00000060, 0x0000005f, 0x0000005e, 0x0000004d, 0x000500aa,
    0x00000002, 0x00000061, 0x0000003f, 0x0000005a, 0x000600a9, 0x00000003, 0x00000062, 0x00000061,
    0x0000004c, 0x00000060, 0x000500aa, 0x00000002, 0x00000063, 0x0000003f, 0x0000004c, 0x000600a9,
    0x00000003, 0x00000064, 0x00000063, 0x0000005c, 0x00000062, 0x000500aa, 0x00000002, 0x00000065,
    0x0000003f, 0x00000056, 0x000600a9, 0x00000003, 0x00000066, 0x00000065, 0x00000059, 0x00000064,
    0x000500aa, 0x00000002, 0x00000067, 0x0000003f, 0x00000036, 0x000600a9, 0x00000003, 0x00000068,
    0x00000067, 0x00000057, 0x00000066, 0x000500aa, 0x00000002, 0x00000069, 0x0000003f, 0x00000032,
    0x000600a9, 0x00000003, 0x0000006a, 0x00000069, 0x00000055, 0x00000068, 0x000500aa, 0x00000002,
    0x0000006b, 0x0000003f, 0x0000001c, 0x000600a9, 0x00000003, 0x0000006c, 0x0000006b, 0x00000054,
    0x0000006a, 0x000500aa, 0x00000002, 0x0000006d, 0x0000003f, 0x00000017, 0x000600a9, 0x00000003,
    0x0000006e, 0x0000006d, 0x00000050, 0x0000006c, 0x000500c4, 0x00000003, 0x0000006f, 0x0000006e,
    0x00000017, 0x000500c5, 0x00000003, 0x00000070, 0x00000017, 0x0000006f, 0x000500c2, 0x00000003,
    0x00000071, 0x0000003c, 0x00000056, 0x000500c7, 0x00000003, 0x00000072, 0x00000071, 0x0000003e,
    0x000500aa, 0x00000002, 0x00000073, 0x0000003b, 0x00000040, 0x000500aa, 0x00000002, 0x00000074,
    0x0000003b, 0x00000042, 0x000500aa, 0x00000002, 0x00000075, 0x0000003b, 0x00000044, 0x000500aa,
    0x00000002, 0x00000076, 0x0000003b, 0x00000046, 0x000500aa, 0x00000002, 0x00000077, 0x0000003b,
    0x00000048, 0x000500aa, 0x00000002, 0x00000078, 0x0000003b, 0x0000004a, 0x000600a9, 0x00000003,
    0x00000079, 0x00000076, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x0000007a, 0x00000075,
    0x0000004c, 0x00000079, 0x000600a9, 0x00000003, 0x0000007b, 0x00000073, 0x0000001c, 0x0000007a,
    0x000600a9, 0x00000003, 0x0000007c, 0x00000076, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003,
    0x0000007d, 0x00000075, 0x0000004c, 0x0000007c, 0x000600a9, 0x00000003, 0x0000007e, 0x00000074,
    0x00000036, 0x0000007d, 0x000600a9, 0x00000003, 0x0000007f, 0x00000073, 0x00000032, 0x0000007e,
    0x000600a9, 0x00000003, 0x00000080, 0x00000077, 0x00000017, 0x00000032, 0x000600a9, 0x00000003,
    0x00000081, 0x00000074, 0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x00000082, 0x00000074,
    0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x00000083, 0x00000073, 0x00000017, 0x00000082,
    0x000600a9, 0x00000003, 0x00000084, 0x00000075, 0x00000017, 0x0000004c, 0x000600a9, 0x00000003,
    0x00000085, 0x00000078, 0x0000005a, 0x00000084, 0x000600a9, 0x00000003, 0x00000086, 0x00000076,
    0x00000017, 0x0000004d, 0x000600a9, 0x00000003, 0x00000087, 0x00000078, 0x0000002a, 0x00000086,
    0x000500aa, 0x00000002, 0x00000088, 0x00000072, 0x0000004d, 0x000600a9, 0x00000003, 0x00000089,
    0x00000088, 0x00000087, 0x0000004d, 0x000500aa, 0x00000002, 0x0000008a, 0x00000072, 0x0000005a,
    0x000600a9, 0x00000003, 0x0000008b, 0x0000008a, 0x0000004c, 0x00000089, 0x000500aa, 0x00000002,
    0x0000008c, 0x00000072, 0x0000004c, 0x000600a9, 0x00000003, 0x0000008d, 0x0000008c, 0x00000085,
    0x0000008b, 0x000500aa, 0x00000002, 0x0000008e, 0x00000072, 0x00000056, 0x000600a9, 0x00000003,
    0x0000008f, 0x0000008e, 0x00000083, 0x0000008d, 0x000500aa, 0x00000002, 0x00000090, 0x00000072,
    0x00000036, 0x000600a9, 0x00000003, 0x00000091, 0x00000090, 0x00000081, 0x0000008f, 0x000500aa,
    0x00000002, 0x00000092, 0x00000072, 0x00000032, 0x000600a9, 0x00000003, 0x00000093, 0x00000092,
    0x00000080, 0x00000091, 0x000500aa, 0x00000002, 0x00000094, 0x00000072, 0x0000001c, 0x000600a9,
    0x00000003, 0x00000095, 0x00000094, 0x0000007f, 0x00000093, 0x000500aa, 0x00000002, 0x00000096,
    0x00000072, 0x00000017, 0x000600a9, 0x00000003, 0x00000097, 0x00000096, 0x0000007b, 0x00000095,
    0x000500c4, 0x00000003, 0x00000098, 0x00000097, 0x00000056, 0x000500c5, 0x00000003, 0x00000099,
    0x00000070, 0x00000098, 0x000500c2, 0x00000003, 0x0000009a, 0x0000003c, 0x0000002a, 0x000500c7,
    0x00000003, 0x0000009b, 0x0000009a, 0x0000003e, 0x000500aa, 0x00000002, 0x0000009c, 0x0000003b,
    0x00000040, 0x000500aa, 0x00000002, 0x0000009d, 0x0000003b, 0x00000042, 0x000500aa, 0x00000002,
    0x0000009e, 0x0000003b, 0x00000044, 0x000500aa, 0x00000002, 0x0000009f, 0x0000003b, 0x00000046,
    0x000500aa, 0x00000002, 0x000000a0, 0x0000003b, 0x00000048, 0x000500aa, 0x00000002, 0x000000a1,
    0x0000003b, 0x0000004a, 0x000600a9, 0x00000003, 0x000000a2, 0x0000009f, 0x0000004d, 0x00000017,
    0x000600a9, 0x00000003, 0x000000a3, 0x0000009e, 0x0000004c, 0x000000a2, 0x000600a9, 0x00000003,
    0x000000a4, 0x0000009c, 0x0000001c, 0x000000a3, 0x000600a9, 0x00000003, 0x000000a5, 0x0000009f,
    0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x000000a6, 0x0000009e, 0x0000004c, 0x000000a5,
    0x000600a9, 0x00000003, 0x000000a7, 0x0000009d, 0x00000036, 0x000000a6, 0x000600a9, 0x00000003,
    0x000000a8, 0x0000009c, 0x00000032, 0x000000a7, 0x000600a9, 0x00000003, 0x000000a9, 0x000000a0,
    0x00000017, 0x00000032, 0x000600a9, 0x00000003, 0x000000aa, 0x0000009d, 0x00000056, 0x00000036,
    0x000600a9, 0x00000003, 0x000000ab, 0x0000009d, 0x00000056, 0x00000036, 0x000600a9, 0x00000003,
    0x000000ac, 0x0000009c, 0x00000017, 0x000000ab, 0x000600a9, 0x00000003, 0x000000ad, 0x0000009e,
    0x00000017, 0x0000004c, 0x000600a9, 0x00000003, 0x000000ae, 0x000000a1, 0x0000005a, 0x000000ad,
    0x000600a9, 0x00000003, 0x000000af, 0x0000009f, 0x00000017, 0x0000004d, 0x000600a9, 0x00000003,
    0x000000b0, 0x000000a1, 0x0000002a, 0x000000af, 0x000500aa, 0x00000002, 0x000000b1, 0x0000009b,
    0x0000004d, 0x000600a9, 0x00000003, 0x000000b2, 0x000000b1, 0x000000b0, 0x0000004d, 0x000500aa,
    0x00000002, 0x000000b3, 0x0000009b, 0x0000005a, 0x000600a9, 0x00000003, 0x000000b4, 0x000000b3,
    0x0000004c, 0x000000b2, 0x000500aa, 0x00000002, 0x000000b5, 0x0000009b, 0x0000004c, 0x000600a9,
    0x00000003, 0x000000b6, 0x000000b5, 0x000000ae, 0x000000b4, 0x000500aa, 0x00000002, 0x000000b7,
    0x0000009b, 0x00000056, 0x000600a9, 0x00000003, 0x000000b8, 0x000000b7, 0x000000ac, 0x000000b6,
    0x000500aa, 0x00000002, 0x000000b9, 0x0000009b, 0x00000036, 0x000600a9, 0x00000003, 0x000000ba,
    0x000000b9, 0x000000aa, 0x000000b8, 0x000500aa, 0x00000002, 0x000000bb, 0x0000009b, 0x00000032,
    0x000600a9, 0x00000003, 0x000000bc, 0x000000bb, 0x000000a9, 0x000000ba, 0x000500aa, 0x00000002,
    0x000000bd, 0x0000009b, 0x0000001c, 0x000600a9, 0x00000003, 0x000000be, 0x000000bd, 0x000000a8,
    0x000000bc, 0x000500aa, 0x00000002, 0x000000bf, 0x0000009b, 0x00000017, 0x000600a9, 0x00000003,
    0x000000c0, 0x000000bf, 0x000000a4, 0x000000be, 0x000500c4, 0x00000003, 0x000000c1, 0x000000c0,
    0x0000002a, 0x000500c5, 0x00000003, 0x000000c2, 0x00000099, 0x000000c1, 0x000500c2, 0x00000003,
    0x000000c4, 0x0000003c, 0x000000c3, 0x000500c7, 0x00000003, 0x000000c5, 0x000000c4, 0x0000003e,
    0x000500aa, 0x00000002, 0x000000c6, 0x0000003b, 0x00000040, 0x000500aa, 0x00000002, 0x000000c7,
    0x0000003b, 0x00000042, 0x000500aa, 0x00000002, 0x000000c8, 0x0000003b, 0x00000044, 0x000500aa,
    0x00000002, 0x000000c9, 0x0000003b, 0x00000046, 0x000500aa, 0x00000002, 0x000000ca, 0x0000003b,
    0x00000048, 0x000500aa, 0x00000002, 0x000000cb, 0x0000003b, 0x0000004a, 0x000600a9, 0x00000003,
    0x000000cc, 0x000000c9, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x000000cd, 0x000000c8,
    0x0000004c, 0x000000cc, 0x000600a9, 0x00000003, 0x000000ce, 0x000000c6, 0x0000001c, 0x000000cd,
    0x000600a9, 0x00000003, 0x000000cf, 0x000000c9, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003,
    0x000000d0, 0x000000c8, 0x0000004c, 0x000000cf, 0x000600a9, 0x00000003, 0x000000d1, 0x000000c7,
    0x00000036, 0x000000d0, 0x000600a9, 0x00000003, 0x000000d2, 0x000000c6, 0x00000032, 0x000000d1,
    0x000600a9, 0x00000003, 0x000000d3, 0x000000ca, 0x00000017, 0x00000032, 0x000600a9, 0x00000003,
    0x000000d4, 0x000000c7, 0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x000000d5, 0x000000c7,
    0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x000000d6, 0x000000c6, 0x00000017, 0x000000d5,
    0x000600a9, 0x00000003, 0x000000d7, 0x000000c8, 0x00000017, 0x0000004c, 0x000600a9, 0x00000003,
    0x000000d8, 0x000000cb, 0x0000005a, 0x000000d7, 0x000600a9, 0x00000003, 0x000000d9, 0x000000c9,
    0x00000017, 0x0000004d, 0x000600a9, 0x00000003, 0x000000da, 0x000000cb, 0x0000002a, 0x000000d9,
    0x000500aa, 0x00000002, 0x000000db, 0x000000c5, 0x0000004d, 0x000600a9, 0x00000003, 0x000000dc,
    0x000000db, 0x000000da, 0x0000004d, 0x000500aa, 0x00000002, 0x000000dd, 0x000000c5, 0x0000005a,
    0x000600a9, 0x00000003, 0x000000de, 0x000000dd, 0x0000004c, 0x000000dc, 0x000500aa, 0x00000002,
    0x000000df, 0x000000c5, 0x0000004c, 0x000600a9, 0x00000003, 0x000000e0, 0x000000df, 0x000000d8,
    0x000000de, 0x000500aa, 0x00000002, 0x000000e1, 0x000000c5, 0x00000056, 0x000600a9, 0x00000003,
    0x000000e2, 0x000000e1, 0x000000d6, 0x000000e0, 0x000500aa, 0x00000002, 0x000000e3, 0x000000c5,
    0x00000036, 0x000600a9, 0x00000003, 0x000000e4, 0x000000e3, 0x000000d4, 0x000000e2, 0x000500aa,
    0x00000002, 0x000000e5, 0x000000c5, 0x00000032, 0x000600a9, 0x00000003, 0x000000e6, 0x000000e5,
    0x000000d3, 0x000000e4, 0x000500aa, 0x00000002, 0x000000e7, 0x000000c5, 0x0000001c, 0x000600a9,
    0x00000003, 0x000000e8, 0x000000e7, 0x000000d2, 0x000000e6, 0x000500aa, 0x00000002, 0x000000e9,
    0x000000c5, 0x00000017, 0x000600a9, 0x00000003, 0x000000ea, 0x000000e9, 0x000000ce, 0x000000e8,
    0x000500c4, 0x00000003, 0x000000eb, 0x000000ea, 0x000000c3, 0x000500c5, 0x00000003, 0x000000ec,
    0x000000c2, 0x000000eb, 0x000500c2, 0x00000003, 0x000000ee, 0x0000003c, 0x000000ed, 0x000500c7,
    0x00000003, 0x000000ef, 0x000000ee, 0x0000003e, 0x000500aa, 0x00000002, 0x000000f0, 0x0000003b,
    0x00000040, 0x000500aa, 0x00000002, 0x000000f1, 0x0000003b, 0x00000042, 0x000500aa, 0x00000002,
    0x000000f2, 0x0000003b, 0x00000044, 0x000500aa, 0x00000002, 0x000000f3, 0x0000003b, 0x00000046,
    0x000500aa, 0x00000002, 0x000000f4, 0x0000003b, 0x00000048, 0x000500aa, 0x00000002, 0x000000f5,
    0x0000003b, 0x0000004a, 0x000600a9, 0x00000003, 0x000000f6, 0x000000f3, 0x0000004d, 0x00000017,
    0x000600a9, 0x00000003, 0x000000f7, 0x000000f2, 0x0000004c, 0x000000f6, 0x000600a9, 0x00000003,
    0x000000f8, 0x000000f0, 0x0000001c, 0x000000f7, 0x000600a9, 0x00000003, 0x000000f9, 0x000000f3,
    0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x000000fa, 0x000000f2, 0x0000004c, 0x000000f9,
    0x000600a9, 0x00000003, 0x000000fb, 0x000000f1, 0x00000036, 0x000000fa, 0x000600a9, 0x00000003,
    0x000000fc, 0x000000f0, 0x00000032, 0x000000fb, 0x000600a9, 0x00000003, 0x000000fd, 0x000000f4,
    0x00000017, 0x00000032, 0x000600a9, 0x00000003, 0x000000fe, 0x000000f1, 0x00000056, 0x00000036,
    0x000600a9, 0x00000003, 0x000000ff, 0x000000f1, 0x00000056, 0x00000036, 0x000600a9, 0x00000003,
    0x00000100, 0x000000f0, 0x00000017, 0x000000ff, 0x000600a9, 0x00000003, 0x00000101, 0x000000f2,
    0x00000017, 0x0000004c, 0x000600a9, 0x00000003, 0x00000102, 0x000000f5, 0x0000005a, 0x00000101,
    0x000600a9, 0x00000003, 0x00000103, 0x000000f3, 0x00000017, 0x0000004d, 0x000600a9, 0x00000003,
    0x00000104, 0x000000f5, 0x0000002a, 0x00000103, 0x000500aa, 0x00000002, 0x00000105, 0x000000ef,
    0x0000004d, 0x000600a9, 0x00000003, 0x00000106, 0x00000105, 0x00000104, 0x0000004d, 0x000500aa,
    0x00000002, 0x00000107, 0x000000ef, 0x0000005a, 0x000600a9, 0x00000003, 0x00000108, 0x00000107,
    0x0000004c, 0x00000106, 0x000500aa, 0x00000002, 0x00000109, 0x000000ef, 0x0000004c, 0x000600a9,
    0x00000003, 0x0000010a, 0x00000109, 0x00000102, 0x00000108, 0x000500aa, 0x00000002, 0x0000010b,
    0x000000ef, 0x00000056, 0x000600a9, 0x00000003, 0x0000010c, 0x0000010b, 0x00000100, 0x0000010a,
    0x000500aa, 0x00000002, 0x0000010d, 0x000000ef, 0x00000036, 0x000600a9, 0x00000003, 0x0000010e,
    0x0000010d, 0x000000fe, 0x0000010c, 0x000500aa, 0x00000002, 0x0000010f, 0x000000ef, 0x00000032,
    0x000600a9, 0x00000003, 0x00000110, 0x0000010f, 0x000000fd, 0x0000010e, 0x000500aa, 0x00000002,
    0x00000111, 0x000000ef, 0x0000001c, 0x000600a9, 0x00000003, 0x00000112, 0x00000111, 0x000000fc,
    0x00000110, 0x000500aa, 0x00000002, 0x00000113, 0x000000ef, 0x00000017, 0x000600a9, 0x00000003,
    0x00000114, 0x00000113, 0x000000f8, 0x00000112, 0x000500c4, 0x00000003, 0x00000115, 0x00000114,
    0x000000ed, 0x000500c5, 0x00000003, 0x00000116, 0x000000ec, 0x00000115, 0x000500c2, 0x00000003,
    0x00000118, 0x0000003c, 0x00000117, 0x000500c7, 0x00000003, 0x00000119, 0x00000118, 0x0000003e,
    0x000500aa, 0x00000002, 0x0000011a, 0x0000003b, 0x00000040, 0x000500aa, 0x00000002, 0x0000011b,
    0x0000003b, 0x00000042, 0x000500aa, 0x00000002, 0x0000011c, 0x0000003b, 0x00000044, 0x000500aa,
    0x00000002, 0x0000011d, 0x0000003b, 0x00000046, 0x000500aa, 0x00000002, 0x0000011e, 0x0000003b,
    0x00000048, 0x000500aa, 0x00000002, 0x0000011f, 0x0000003b, 0x0000004a, 0x000600a9, 0x00000003,
    0x00000120, 0x0000011d, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x00000121, 0x0000011c,
    0x0000004c, 0x00000120, 0x000600a9, 0x00000003, 0x00000122, 0x0000011a, 0x0000001c, 0x00000121,
    0x000600a9, 0x00000003, 0x00000123, 0x0000011d, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003,
    0x00000124, 0x0000011c, 0x0000004c, 0x00000123, 0x000600a9, 0x00000003, 0x00000125, 0x0000011b,
    0x00000036, 0x00000124, 0x000600a9, 0x00000003, 0x00000126, 0x0000011a, 0x00000032, 0x00000125,
    0x000600a9, 0x00000003, 0x00000127, 0x0000011e, 0x00000017, 0x00000032, 0x000600a9, 0x00000003,
    0x00000128, 0x0000011b, 0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x00000129, 0x0000011b,
    0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x0000012a, 0x0000011a, 0x00000017, 0x00000129,
    0x000600a9, 0x00000003, 0x0000012b, 0x0000011c, 0x00000017, 0x0000004c, 0x000600a9, 0x00000003,
    0x0000012c, 0x0000011f, 0x0000005a, 0x0000012b, 0x000600a9, 0x00000003, 0x0000012d, 0x0000011d,
    0x00000017, 0x0000004d, 0x000600a9, 0x00000003, 0x0000012e, 0x0000011f, 0x0000002a, 0x0000012d,
    0x000500aa, 0x00000002, 0x0000012f, 0x00000119, 0x0000004d, 0x000600a9, 0x00000003, 0x00000130,
    0x0000012f, 0x0000012e, 0x0000004d, 0x000500aa, 0x00000002, 0x00000131, 0x00000119, 0x0000005a,
    0x000600a9, 0x00000003, 0x00000132, 0x00000131, 0x0000004c, 0x00000130, 0x000500aa, 0x00000002,
    0x00000133, 0x00000119, 0x0000004c, 0x000600a9, 0x00000003, 0x00000134, 0x00000133, 0x0000012c,
    0x00000132, 0x000500aa, 0x00000002, 0x00000135, 0x00000119, 0x00000056, 0x000600a9, 0x00000003,
    0x00000136, 0x00000135, 0x0000012a, 0x00000134, 0x000500aa, 0x00000002, 0x00000137, 0x00000119,
    0x00000036, 0x000600a9, 0x00000003, 0x00000138, 0x00000137, 0x00000128, 0x00000136, 0x000500aa,
    0x00000002, 0x00000139, 0x00000119, 0x00000032, 0x000600a9, 0x00000003, 0x0000013a, 0x00000139,
    0x00000127, 0x00000138, 0x000500aa, 0x00000002, 0x0000013b, 0x00000119, 0x0000001c, 0x000600a9,
    0x00000003, 0x0000013c, 0x0000013b, 0x00000126, 0x0000013a, 0x000500aa, 0x00000002, 0x0000013d,
    0x00000119, 0x00000017, 0x000600a9, 0x00000003, 0x0000013e, 0x0000013d, 0x00000122, 0x0000013c,
    0x000500c4, 0x00000003, 0x0000013f, 0x0000013e, 0x00000117, 0x000500c5, 0x00000003, 0x00000140,
    0x00000116, 0x0000013f, 0x000500c2, 0x00000003, 0x00000142, 0x0000003c, 0x00000141, 0x000500c7,
    0x00000003, 0x00000143, 0x00000142, 0x0000003e, 0x000500aa, 0x00000002, 0x00000144, 0x0000003b,
    0x00000040, 0x000500aa, 0x00000002, 0x00000145, 0x0000003b, 0x00000042, 0x000500aa, 0x00000002,
    0x00000146, 0x0000003b, 0x00000044, 0x000500aa, 0x00000002, 0x00000147, 0x0000003b, 0x00000046,
    0x000500aa, 0x00000002, 0x00000148, 0x0000003b, 0x00000048, 0x000500aa, 0x00000002, 0x00000149,
    0x0000003b, 0x0000004a, 0x000600a9, 0x00000003, 0x0000014a, 0x00000147, 0x0000004d, 0x00000017,
    0x000600a9, 0x00000003, 0x0000014b, 0x00000146, 0x0000004c, 0x0000014a, 0x000600a9, 0x00000003,
    0x0000014c, 0x00000144, 0x0000001c, 0x0000014b, 0x000600a9, 0x00000003, 0x0000014d, 0x00000147,
    0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x0000014e, 0x00000146, 0x0000004c, 0x0000014d,
    0x000600a9, 0x00000003, 0x0000014f, 0x00000145, 0x00000036, 0x0000014e, 0x000600a9, 0x00000003,
    0x00000150, 0x00000144, 0x00000032, 0x0000014f, 0x000600a9, 0x00000003, 0x00000151, 0x00000148,
    0x00000017, 0x00000032, 0x000600a9, 0x00000003, 0x00000152, 0x00000145, 0x00000056, 0x00000036,
    0x000600a9, 0x00000003, 0x00000153, 0x00000145, 0x00000056, 0x00000036, 0x000600a9, 0x00000003,
    0x00000154, 0x00000144, 0x00000017, 0x00000153, 0x000600a9, 0x00000003, 0x00000155, 0x00000146,
    0x00000017, 0x0000004c, 0x000600a9, 0x00000003, 0x00000156, 0x00000149, 0x0000005a, 0x00000155,
    0x000600a9, 0x00000003, 0x00000157, 0x00000147, 0x00000017, 0x0000004d, 0x000600a9, 0x00000003,
    0x00000158, 0x00000149, 0x0000002a, 0x00000157, 0x000500aa, 0x00000002, 0x00000159, 0x00000143,
    0x0000004d, 0x000600a9, 0x00000003, 0x0000015a, 0x00000159, 0x00000158, 0x0000004d, 0x000500aa,
    0x00000002, 0x0000015b, 0x00000143, 0x0000005a, 0x000600a9, 0x00000003, 0x0000015c, 0x0000015b,
    0x0000004c, 0x0000015a, 0x000500aa, 0x00000002, 0x0000015d, 0x00000143, 0x0000004c, 0x000600a9,
    0x00000003, 0x0000015e, 0x0000015d, 0x00000156, 0x0000015c, 0x000500aa, 0x00000002, 0x0000015f,
    0x00000143, 0x00000056, 0x000600a9, 0x00000003, 0x00000160, 0x0000015f, 0x00000154, 0x0000015e,
    0x000500aa, 0x00000002, 0x00000161, 0x00000143, 0x00000036, 0x000600a9, 0x00000003, 0x00000162,
    0x00000161, 0x00000152, 0x00000160, 0x000500aa, 0x00000002, 0x00000163, 0x00000143, 0x00000032,
    0x000600a9, 0x00000003, 0x00000164, 0x00000163, 0x00000151, 0x00000162, 0x000500aa, 0x00000002,
    0x00000165, 0x00000143, 0x0000001c, 0x000600a9, 0x00000003, 0x00000166, 0x00000165, 0x00000150,
    0x00000164, 0x000500aa, 0x00000002, 0x00000167, 0x00000143, 0x00000017, 0x000600a9, 0x00000003,
    0x00000168, 0x00000167, 0x0000014c, 0x00000166, 0x000500c4, 0x00000003, 0x00000169, 0x00000168,
    0x00000141, 0x000500c5, 0x00000003, 0x0000016a, 0x00000140, 0x00000169, 0x000500c2, 0x00000003,
    0x0000016c, 0x0000003c, 0x0000016b, 0x000500c7, 0x00000003, 0x0000016d, 0x0000016c, 0x0000003e,
    0x000500aa, 0x00000002, 0x0000016e, 0x0000003b, 0x00000040, 0x000500aa, 0x00000002, 0x0000016f,
    0x0000003b, 0x00000042, 0x000500aa, 0x00000002, 0x00000170, 0x0000003b, 0x00000044, 0x000500aa,
    0x00000002, 0x00000171, 0x0000003b, 0x00000046, 0x000500aa, 0x00000002, 0x00000172, 0x0000003b,
    0x00000048, 0x000500aa, 0x00000002, 0x00000173, 0x0000003b, 0x0000004a, 0x000600a9, 0x00000003,
    0x00000174, 0x00000171, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003, 0x00000175, 0x00000170,
    0x0000004c, 0x00000174, 0x000600a9, 0x00000003, 0x00000176, 0x0000016e, 0x0000001c, 0x00000175,
    0x000600a9, 0x00000003, 0x00000177, 0x00000171, 0x0000004d, 0x00000017, 0x000600a9, 0x00000003,
    0x00000178, 0x00000170, 0x0000004c, 0x00000177, 0x000600a9, 0x00000003, 0x00000179, 0x0000016f,
    0x00000036, 0x00000178, 0x000600a9, 0x00000003, 0x0000017a, 0x0000016e, 0x00000032, 0x00000179,
    0x000600a9, 0x00000003, 0x0000017b, 0x00000172, 0x00000017, 0x00000032, 0x000600a9, 0x00000003,
    0x0000017c, 0x0000016f, 0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x0000017d, 0x0000016f,
    0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x0000017e, 0x0000016e, 0x00000017, 0x0000017d,
    0x000600a9, 0x00000003, 0x0000017f, 0x00000170, 0x00000017, 0x0000004c, 0x000600a9, 0x00000003,
    0x00000180, 0x00000173, 0x0000005a, 0x0000017f, 0x000600a9, 0x00000003, 0x00000181, 0x00000171,
    0x00000017, 0x0000004d, 0x000600a9, 0x00000003, 0x00000182, 0x00000173, 0x0000002a, 0x00000181,
    0x000500aa, 0x00000002, 0x00000183, 0x0000016d, 0x0000004d, 0x000600a9, 0x00000003, 0x00000184,
    0x00000183, 0x00000182, 0x0000004d, 0x000500aa, 0x00000002, 0x00000185, 0x0000016d, 0x0000005a,
    0x000600a9, 0x00000003, 0x00000186, 0x00000185, 0x0000004c, 0x00000184, 0x000500aa, 0x00000002,
    0x00000187, 0x0000016d, 0x0000004c, 0x000600a9, 0x00000003, 0x00000188, 0x00000187, 0x00000180,
    0x00000186, 0x000500aa, 0x00000002, 0x00000189, 0x0000016d, 0x00000056, 0x000600a9, 0x00000003,
    0x0000018a, 0x00000189, 0x0000017e, 0x00000188, 0x000500aa, 0x00000002, 0x0000018b, 0x0000016d,
    0x00000036, 0x000600a9, 0x00000003, 0x0000018c, 0x0000018b, 0x0000017c, 0x0000018a, 0x000500aa,
    0x00000002, 0x0000018d, 0x0000016d, 0x00000032, 0x000600a9, 0x00000003, 0x0000018e, 0x0000018d,
    0x0000017b, 0x0000018c, 0x000500aa, 0x00000002, 0x0000018f, 0x0000016d, 0x0000001c, 0x000600a9,
    0x00000003, 0x00000190, 0x0000018f, 0x0000017a, 0x0000018e, 0x000500aa, 0x00000002, 0x00000191,
    0x0000016d, 0x00000017, 0x000600a9, 0x00000003, 0x00000192, 0x00000191, 0x00000176, 0x00000190,
    0x000500c4, 0x00000003, 0x00000193, 0x00000192, 0x0000016b, 0x000500c5, 0x00000003, 0x00000194,
    0x0000016a, 0x00000193, 0x0004003d, 0x00000003, 0x00000195, 0x00000029, 0x000500c7, 0x00000003,
    0x00000196, 0x00000195, 0x0000003e, 0x000500aa, 0x00000002, 0x00000197, 0x0000003b, 0x00000040,
    0x000500aa, 0x00000002, 0x00000198, 0x0000003b, 0x00000042, 0x000500aa, 0x00000002, 0x00000199,
    0x0000003b, 0x00000044, 0x000500aa, 0x00000002, 0x0000019a, 0x0000003b, 0x00000046, 0x000500aa,
    0x00000002, 0x0000019b, 0x0000003b, 0x00000048, 0x000500aa, 0x00000002, 0x0000019c, 0x0000003b,
    0x0000004a, 0x000600a9, 0x00000003, 0x0000019d, 0x0000019a, 0x0000004d, 0x00000017, 0x000600a9,
    0x00000003, 0x0000019e, 0x00000199, 0x0000004c, 0x0000019d, 0x000600a9, 0x00000003, 0x0000019f,
    0x00000197, 0x0000001c, 0x0000019e, 0x000600a9, 0x00000003, 0x000001a0, 0x0000019a, 0x0000004d,
    0x00000017, 0x000600a9, 0x00000003, 0x000001a1, 0x00000199, 0x0000004c, 0x000001a0, 0x000600a9,
    0x00000003, 0x000001a2, 0x00000198, 0x00000036, 0x000001a1, 0x000600a9, 0x00000003, 0x000001a3,
    0x00000197, 0x00000032, 0x000001a2, 0x000600a9, 0x00000003, 0x000001a4, 0x0000019b, 0x00000017,
    0x00000032, 0x000600a9, 0x00000003, 0x000001a5, 0x00000198, 0x00000056, 0x00000036, 0x000600a9,
    0x00000003, 0x000001a6, 0x00000198, 0x00000056, 0x00000036, 0x000600a9, 0x00000003, 0x000001a7,
    0x00000197, 0x00000017, 0x000001a6, 0x000600a9, 0x00000003, 0x000001a8, 0x00000199, 0x00000017,
    0x0000004c, 0x000600a9, 0x00000003, 0x000001a9, 0x0000019c, 0x0000005a, 0x000001a8, 0x000600a9,
    0x00000003, 0x000001aa, 0x0000019a, 0x00000017, 0x0000004d, 0x000600a9, 0x00000003, 0x000001ab,
    0x0000019c, 0x0000002a, 0x000001aa, 0x000500aa, 0x00000002, 0x000001ac, 0x00000196, 0x0000004d,
    0x000600a9, 0x00000003, 0x000001ad, 0x000001ac, 0x000001ab, 0x0000004d, 0x000500aa, 0x00000002,
    0x000001ae, 0x00000196, 0x0000005a, 0x000600a9, 0x00000003, 0x000001af, 0x000001ae, 0x0000004c,
    0x000001ad, 0x000500aa, 0x00000002, 0x000001b0, 0x00000196, 0x0000004c, 0x000600a9, 0x00000003,
    0x000001b1, 0x000001b0, 0x000001a9, 0x000001af, 0x000500aa, 0x00000002, 0x000001b2, 0x00000196,
    0x00000056, 0x000600a9, 0x00000003, 0x000001b3, 0x000001b2, 0x000001a7, 0x000001b1, 0x000500aa,
    0x00000002, 0x000001b4, 0x00000196, 0x00000036, 0x000600a9, 0x00000003, 0x000001b5, 0x000001b4,
    0x000001a5, 0x000001b3, 0x000500aa, 0x00000002, 0x000001b6, 0x00000196, 0x00000032, 0x000600a9,
    0x00000003, 0x000001b7, 0x000001b6, 0x000001a4, 0x000001b5, 0x000500aa, 0x00000002, 0x000001b8,
    0x00000196, 0x0000001c, 0x000600a9, 0x00000003, 0x000001b9, 0x000001b8, 0x000001a3, 0x000001b7,
    0x000500aa, 0x00000002, 0x000001ba, 0x00000196, 0x00000017, 0x000600a9, 0x00000003, 0x000001bb,
    0x000001ba, 0x0000019f, 0x000001b9, 0x0003003e, 0x00000029, 0x000001bb, 0x0003003e, 0x00000027,
    0x00000194, 0x000200f9, 0x0000002e, 0x000200f8, 0x0000002e, 0x0004003d, 0x00000003, 0x000001bc,
    0x0000002b, 0x00050080, 0x00000003, 0x000001bd, 0x000001bc, 0x0000001c, 0x0003003e, 0x0000002b,
    0x000001bd, 0x000200f9, 0x0000002c, 0x000200f8, 0x0000002f, 0x00050084, 0x00000003, 0x000001be,
    0x00000019, 0x00000032, 0x0004003d, 0x00000003, 0x000001bf, 0x00000027, 0x00060041, 0x0000000b,
    0x000001c0, 0x00000014, 0x00000017, 0x000001be, 0x0003003e, 0x000001c0, 0x000001bf, 0x00050080,
    0x00000003, 0x000001c1, 0x000001be, 0x0000001c, 0x0004003d, 0x00000003, 0x000001c2, 0x00000029,
    0x00060041, 0x0000000b, 0x000001c3, 0x00000014, 0x00000017, 0x000001c1, 0x0003003e, 0x000001c3,
    0x000001c2, 0x000100fd, 0x00010038,
];

pub const SPIRV_DFA_MASK: &[u32] = &[
    0x07230203, 0x00010000, 0x00000000, 0x000000d0, 0x00000000, 0x00020011, 0x00000001, 0x0003000e,
    0x00000000, 0x00000001, 0x0006000f, 0x00000005, 0x0000001b, 0x6e69616d, 0x00000000, 0x00000009,
    0x00060010, 0x0000001b, 0x00000011, 0x00000040, 0x00000001, 0x00000001, 0x00040047, 0x00000009,
    0x0000000b, 0x0000001c, 0x00040047, 0x0000000a, 0x00000006, 0x00000004, 0x00030047, 0x0000000c,
    0x00000003, 0x00050048, 0x0000000c, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x0000000e,
    0x00000022, 0x00000000, 0x00040047, 0x0000000e, 0x00000021, 0x00000000, 0x00030047, 0x0000000f,
    0x00000003, 0x00050048, 0x0000000f, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000011,
    0x00000022, 0x00000000, 0x00040047, 0x00000011, 0x00000021, 0x00000001, 0x00030047, 0x00000012,
    0x00000003, 0x00050048, 0x00000012, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000014,
    0x00000022, 0x00000000, 0x00040047, 0x00000014, 0x00000021, 0x00000002, 0x00030047, 0x00000015,
    0x00000003, 0x00050048, 0x00000015, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000017,
    0x00000022, 0x00000000, 0x00040047, 0x00000017, 0x00000021, 0x00000003, 0x00030047, 0x00000018,
    0x00000003, 0x00050048, 0x00000018, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x0000001a,
    0x00000022, 0x00000000, 0x00040047, 0x0000001a, 0x00000021, 0x00000004, 0x00020013, 0x00000001,
    0x00020014, 0x00000002, 0x00040015, 0x00000003, 0x00000020, 0x00000000, 0x00030021, 0x00000004,
    0x00000001, 0x00040020, 0x00000005, 0x00000007, 0x00000003, 0x00040017, 0x00000006, 0x00000003,
    0x00000003, 0x00040020, 0x00000007, 0x00000001, 0x00000006, 0x00040020, 0x00000008, 0x00000001,
    0x00000003, 0x0003001d, 0x0000000a, 0x00000003, 0x00040020, 0x0000000b, 0x00000002, 0x00000003,
    0x0003001e, 0x0000000c, 0x0000000a, 0x00040020, 0x0000000d, 0x00000002, 0x0000000c, 0x0003001e,
    0x0000000f, 0x0000000a, 0x00040020, 0x00000010, 0x00000002, 0x0000000f, 0x0003001e, 0x00000012,
    0x0000000a, 0x00040020, 0x00000013, 0x00000002, 0x00000012, 0x0003001e, 0x00000015, 0x0000000a,
    0x00040020, 0x00000016, 0x00000002, 0x00000015, 0x0003001e, 0x00000018, 0x0000000a, 0x00040020,
    0x00000019, 0x00000002, 0x00000018, 0x0004002b, 0x00000003, 0x0000001d, 0x00000000, 0x0004002b,
    0x00000003, 0x00000022, 0x00000001, 0x0004002b, 0x00000003, 0x00000028, 0x00000040, 0x0004002b,
    0x00000003, 0x0000002e, 0x00000010, 0x0004002b, 0x00000003, 0x00000037, 0x00000004, 0x0004002b,
    0x00000003, 0x00000045, 0x00000002, 0x0004002b, 0x00000003, 0x00000049, 0x00000003, 0x0004002b,
    0x00000003, 0x0000004b, 0x00000008, 0x0004002b, 0x00000003, 0x0000004e, 0x000000ff, 0x0004002b,
    0x00000003, 0x00000051, 0x0000002f, 0x0004002b, 0x00000003, 0x00000053, 0x0000002a, 0x0004002b,
    0x00000003, 0x00000055, 0x00000022, 0x0004002b, 0x00000003, 0x00000057, 0x00000027, 0x0004002b,
    0x00000003, 0x00000059, 0x0000000a, 0x0004002b, 0x00000003, 0x0000005b, 0x0000005c, 0x0004002b,
    0x00000003, 0x0000005d, 0x00000005, 0x0004002b, 0x00000003, 0x0000005e, 0x00000007, 0x0004002b,
    0x00000003, 0x0000006a, 0x00000006, 0x0004002b, 0x00000003, 0x00000090, 0x00000020, 0x0004002b,
    0x00000003, 0x000000b9, 0x0000007b, 0x0004002b, 0x00000003, 0x000000bc, 0x0000007d, 0x0004003b,
    0x00000007, 0x00000009, 0x00000001, 0x0004003b, 0x0000000d, 0x0000000e, 0x00000002, 0x0004003b,
    0x00000010, 0x00000011, 0x00000002, 0x0004003b, 0x00000013, 0x00000014, 0x00000002, 0x0004003b,
    0x00000016, 0x00000017, 0x00000002, 0x0004003b, 0x00000019, 0x0000001a, 0x00000002, 0x00050036,
    0x00000001, 0x0000001b, 0x00000000, 0x00000004, 0x000200f8, 0x0000001c, 0x0004003b, 0x00000005,
    0x0000002a, 0x00000007, 0x0004003b, 0x00000005, 0x0000002d, 0x00000007, 0x0004003b, 0x00000005,
    0x0000002f, 0x00000007, 0x0004003b, 0x00000005, 0x00000036, 0x00000007, 0x0004003b, 0x00000005,
    0x00000038, 0x00000007, 0x00050041, 0x00000008, 0x0000001e, 0x00000009, 0x0000001d, 0x0004003d,
    0x00000003, 0x0000001f, 0x0000001e, 0x00060041, 0x0000000b, 0x00000020, 0x0000000e, 0x0000001d,
    0x0000001d, 0x0004003d, 0x00000003, 0x00000021, 0x00000020, 0x00060041, 0x0000000b, 0x00000023,
    0x0000000e, 0x0000001d, 0x00000022, 0x0004003d, 0x00000003, 0x00000024, 0x00000023, 0x000500ae,
    0x00000002, 0x00000025, 0x0000001f, 0x00000024, 0x000300f7, 0x00000027, 0x00000000, 0x000400fa,
    0x00000025, 0x00000026, 0x00000027, 0x000200f8, 0x00000026, 0x000100fd, 0x000200f8, 0x00000027,
    0x00050084, 0x00000003, 0x00000029, 0x0000001f, 0x00000028, 0x00060041, 0x0000000b, 0x0000002b,
    0x00000014, 0x0000001d, 0x0000001f, 0x0004003d, 0x00000003, 0x0000002c, 0x0000002b, 0x0003003e,
    0x0000002a, 0x0000002c, 0x0003003e, 0x0000002d, 0x0000001d, 0x0003003e, 0x0000002f, 0x0000001d,
    0x000200f9, 0x00000030, 0x000200f8, 0x00000030, 0x0004003d, 0x00000003, 0x00000034, 0x0000002f,
    0x000500b0, 0x00000002, 0x00000035, 0x00000034, 0x0000002e, 0x000400f6, 0x00000033, 0x00000032,
    0x00000000, 0x000400fa, 0x00000035, 0x00000031, 0x00000033, 0x000200f8, 0x00000031, 0x0003003e,
    0x00000036, 0x0000001d, 0x0003003e, 0x00000038, 0x0000001d, 0x000200f9, 0x00000039, 0x000200f8,
    0x00000039, 0x0004003d, 0x00000003, 0x0000003d, 0x00000038, 0x000500b0, 0x00000002, 0x0000003e,
    0x0000003d, 0x00000037, 0x000400f6, 0x0000003c, 0x0000003b, 0x00000000, 0x000400fa, 0x0000003e,
    0x0000003a, 0x0000003c, 0x000200f8, 0x0000003a, 0x00050084, 0x00000003, 0x0000003f, 0x00000034,
    0x00000037, 0x00050080, 0x00000003, 0x00000040, 0x0000003f, 0x0000003d, 0x00050080, 0x00000003,
    0x00000041, 0x00000029, 0x00000040, 0x000500b0, 0x00000002, 0x00000042, 0x00000041, 0x00000021,
    0x000300f7, 0x00000044, 0x00000000, 0x000400fa, 0x00000042, 0x00000043, 0x00000044, 0x000200f8,
    0x00000043, 0x000500c2, 0x00000003, 0x00000046, 0x00000041, 0x00000045, 0x00060041, 0x0000000b,
    0x00000047, 0x00000011, 0x0000001d, 0x00000046, 0x0004003d, 0x00000003, 0x00000048, 0x00000047,
    0x000500c7, 0x00000003, 0x0000004a, 0x00000041, 0x00000049, 0x00050084, 0x00000003, 0x0000004c,
    0x0000004a, 0x0000004b, 0x000500c2, 0x00000003, 0x0000004d, 0x00000048, 0x0000004c, 0x000500c7,
    0x00000003, 0x0000004f, 0x0000004d, 0x0000004e, 0x0004003d, 0x00000003, 0x00000050, 0x0000002a,
    0x000500aa, 0x00000002, 0x00000052, 0x0000004f, 0x00000051, 0x000500aa, 0x00000002, 0x00000054,
    0x0000004f, 0x00000053, 0x000500aa, 0x00000002, 0x00000056, 0x0000004f, 0x00000055, 0x000500aa,
    0x00000002, 0x00000058, 0x0000004f, 0x00000057, 0x000500aa, 0x00000002, 0x0000005a, 0x0000004f,
    0x00000059, 0x000500aa, 0x00000002, 0x0000005c, 0x0000004f, 0x0000005b, 0x000600a9, 0x00000003,
    0x0000005f, 0x00000058, 0x0000005e, 0x0000001d, 0x000600a9, 0x00000003, 0x00000060, 0x00000056,
    0x0000005d, 0x0000005f, 0x000600a9, 0x00000003, 0x00000061, 0x00000052, 0x00000022, 0x00000060,
    0x000600a9, 0x00000003, 0x00000062, 0x00000058, 0x0000005e, 0x0000001d, 0x000600a9, 0x00000003,
    0x00000063, 0x00000056, 0x0000005d, 0x00000062, 0x000600a9, 0x00000003, 0x00000064, 0x00000054,
    0x00000049, 0x00000063, 0x000600a9, 0x00000003, 0x00000065, 0x00000052, 0x00000045, 0x00000064,
    0x000600a9, 0x00000003, 0x00000066, 0x0000005a, 0x0000001d, 0x00000045, 0x000600a9, 0x00000003,
    0x00000067, 0x00000054, 0x00000037, 0x00000049, 0x000600a9, 0x00000003, 0x00000068, 0x00000054,
    0x00000037, 0x00000049, 0x000600a9, 0x00000003, 0x00000069, 0x00000052, 0x0000001d, 0x00000068,
    0x000600a9, 0x00000003, 0x0000006b, 0x00000056, 0x0000001d, 0x0000005d, 0x000600a9, 0x00000003,
    0x0000006c, 0x0000005c, 0x0000006a, 0x0000006b, 0x000600a9, 0x00000003, 0x0000006d, 0x00000058,
    0x0000001d, 0x0000005e, 0x000600a9, 0x00000003, 0x0000006e, 0x0000005c, 0x0000004b, 0x0000006d,
    0x000500aa, 0x00000002, 0x0000006f, 0x00000050, 0x0000005e, 0x000600a9, 0x00000003, 0x00000070,
    0x0000006f, 0x0000006e, 0x0000005e, 0x000500aa, 0x00000002, 0x00000071, 0x00000050, 0x0000006a,
    0x000600a9, 0x00000003, 0x00000072, 0x00000071, 0x0000005d, 0x00000070, 0x000500aa, 0x00000002,
    0x00000073, 0x00000050, 0x0000005d, 0x000600a9, 0x00000003, 0x00000074, 0x00000073, 0x0000006c,
    0x00000072, 0x000500aa, 0x00000002, 0x00000075, 0x00000050, 0x00000037, 0x000600a9, 0x00000003,
    0x00000076, 0x00000075, 0x00000069, 0x00000074, 0x000500aa, 0x00000002, 0x00000077, 0x00000050,
    0x00000049, 0x000600a9, 0x00000003, 0x00000078, 0x00000077, 0x00000067, 0x00000076, 0x000500aa,
    0x00000002, 0x00000079, 0x00000050, 0x00000045, 0x000600a9, 0x00000003, 0x0000007a, 0x00000079,
    0x00000066, 0x00000078, 0x000500aa, 0x00000002, 0x0000007b, 0x00000050, 0x00000022, 0x000600a9,
    0x00000003, 0x0000007c, 0x0000007b, 0x00000065, 0x0000007a, 0x000500aa, 0x00000002, 0x0000007d,
    0x00000050, 0x0000001d, 0x000600a9, 0x00000003, 0x0000007e, 0x0000007d, 0x00000061, 0x0000007c,
    0x00050080, 0x00000003, 0x0000007f, 0x00000041, 0x00000022, 0x000500b0, 0x00000002, 0x00000080,
    0x0000007f, 0x00000021, 0x000600a9, 0x00000003, 0x00000081, 0x00000080, 0x0000007f, 0x00000041,
    0x000500c2, 0x00000003, 0x00000082, 0x00000081, 0x00000045, 0x00060041, 0x0000000b, 0x00000083,
    0x00000011, 0x0000001d, 0x00000082, 0x0004003d, 0x00000003, 0x00000084, 0x00000083, 0x000500c7,
    0x00000003, 0x00000085, 0x00000081, 0x00000049, 0x00050084, 0x00000003, 0x00000086, 0x00000085,
    0x0000004b, 0x000500c2, 0x00000003, 0x00000087, 0x00000084, 0x00000086, 0x000500c7, 0x00000003,
    0x00000088, 0x00000087, 0x0000004e, 0x000600a9, 0x00000003, 0x00000089, 0x00000080, 0x00000088,
    0x0000001d, 0x000500aa, 0x00000002, 0x0000008a, 0x00000050, 0x00000045, 0x000500aa, 0x00000002,
    0x0000008b, 0x00000050, 0x00000049, 0x000500aa, 0x00000002, 0x0000008c, 0x00000050, 0x00000037,
    0x000500a6, 0x00000002, 0x0000008d, 0x0000008b, 0x0000008c, 0x000500a6, 0x00000002, 0x0000008e,
    0x0000008a, 0x0000008d, 0x000500aa, 0x00000002, 0x0000008f, 0x0000004f, 0x00000059, 0x000600a9,
    0x00000003, 0x00000091, 0x0000008f, 0x00000059, 0x00000090, 0x000500aa, 0x00000002, 0x00000092,
    0x00000050, 0x00000022, 0x000500aa, 0x00000002, 0x00000093, 0x0000007e, 0x00000045, 0x000500aa,
    0x00000002, 0x00000094, 0x0000007e, 0x00000049, 0x000500a6, 0x00000002, 0x00000095, 0x00000093,
    0x00000094, 0x000500a7, 0x00000002, 0x00000096, 0x00000092, 0x00000095, 0x000500aa, 0x00000002,
    0x00000097, 0x00000050, 0x0000001d, 0x000500aa, 0x00000002, 0x00000098, 0x00000050, 0x00000022,
    0x000500a6, 0x00000002, 0x00000099, 0x00000097, 0x00000098, 0x000500aa, 0x00000002, 0x0000009a,
    0x0000004f, 0x00000051, 0x000500a7, 0x00000002, 0x0000009b, 0x00000099, 0x0000009a, 0x000500aa,
    0x00000002, 0x0000009c, 0x00000089, 0x00000051, 0x000500aa, 0x00000002, 0x0000009d, 0x00000089,
    0x00000053, 0x000500a6, 0x00000002, 0x0000009e, 0x0000009c, 0x0000009d, 0x000500a7, 0x00000002,
    0x0000009f, 0x0000009b, 0x0000009e, 0x000500aa, 0x00000002, 0x000000a0, 0x00000050, 0x0000005d,
    0x000500aa, 0x00000002, 0x000000a1, 0x00000050, 0x0000006a, 0x000500a6, 0x00000002, 0x000000a2,
    0x000000a0, 0x000000a1, 0x000500aa, 0x00000002, 0x000000a3, 0x0000007e, 0x0000001d, 0x000500aa,
    0x00000002, 0x000000a4, 0x00000050, 0x0000005d, 0x000500a7, 0x00000002, 0x000000a5, 0x000000a3,
    0x000000a4, 0x000600a9, 0x00000003, 0x000000a6, 0x000000a5, 0x00000055, 0x00000090, 0x000500aa,
    0x00000002, 0x000000a7, 0x00000050, 0x0000005e, 0x000500aa, 0x00000002, 0x000000a8, 0x00000050,
    0x0000004b, 0x000500a6, 0x00000002, 0x000000a9, 0x000000a7, 0x000000a8, 0x000500aa, 0x00000002,
    0x000000aa, 0x0000007e, 0x0000001d, 0x000500aa, 0x00000002, 0x000000ab, 0x00000050, 0x0000005e,
    0x000500a7, 0x00000002, 0x000000ac, 0x000000aa, 0x000000ab, 0x000600a9, 0x00000003, 0x000000ad,
    0x000000ac, 0x00000057, 0x00000090, 0x000600a9, 0x00000003, 0x000000ae, 0x000000a9, 0x000000ad,
    0x0000004f, 0x000600a9, 0x00000003, 0x000000af, 0x000000a2, 0x000000a6, 0x000000ae, 0x000600a9,
    0x00000003, 0x000000b0, 0x0000009f, 0x00000090, 0x000000af, 0x000600a9, 0x00000003, 0x000000b1,
    0x00000096, 0x00000090, 0x000000b0, 0x000600a9, 0x00000003, 0x000000b2, 0x0000008e, 0x00000091,
    0x000000b1, 0x000500aa, 0x00000002, 0x000000b3, 0x00000050, 0x0000001d, 0x000500aa, 0x00000002,
    0x000000b4, 0x00000050, 0x00000022, 0x000500aa, 0x00000002, 0x000000b5, 0x0000007e, 0x0000001d,
    0x000500a7, 0x00000002, 0x000000b6, 0x000000b4, 0x000000b5, 0x000500a6, 0x00000002, 0x000000b7,
    0x000000b3, 0x000000b6, 0x0004003d, 0x00000003, 0x000000b8, 0x0000002d, 0x000500aa, 0x00000002,
    0x000000ba, 0x0000004f, 0x000000b9, 0x00050080, 0x00000003, 0x000000bb, 0x000000b8, 0x00000022,
    0x000500aa, 0x00000002, 0x000000bd, 0x0000004f, 0x000000bc, 0x00050082, 0x00000003, 0x000000be,
    0x000000b8, 0x00000022, 0x000600a9, 0x00000003, 0x000000bf, 0x000000bd, 0x000000be, 0x000000b8,
    0x000600a9, 0x00000003, 0x000000c0, 0x000000ba, 0x000000bb, 0x000000bf, 0x000600a9, 0x00000003,
    0x000000c1, 0x000000b7, 0x000000c0, 0x000000b8, 0x0003003e, 0x0000002d, 0x000000c1, 0x0003003e,
    0x0000002a, 0x0000007e, 0x0004003d, 0x00000003, 0x000000c2, 0x00000036, 0x00050084, 0x00000003,
    0x000000c3, 0x0000003d, 0x0000004b, 0x000500c4, 0x00000003, 0x000000c4, 0x000000b2, 0x000000c3,
    0x000500c5, 0x00000003, 0x000000c5, 0x000000c2, 0x000000c4, 0x0003003e, 0x00000036, 0x000000c5,
    0x000200f9, 0x00000044, 0x000200f8, 0x00000044, 0x000200f9, 0x0000003b, 0x000200f8, 0x0000003b,
    0x0004003d, 0x00000003, 0x000000c6, 0x00000038, 0x00050080, 0x00000003, 0x000000c7, 0x000000c6,
    0x00000022, 0x0003003e, 0x00000038, 0x000000c7, 0x000200f9, 0x00000039, 0x000200f8, 0x0000003c,
    0x00050084, 0x00000003, 0x000000c8, 0x0000001f, 0x0000002e, 0x00050080, 0x00000003, 0x000000c9,
    0x000000c8, 0x00000034, 0x0004003d, 0x00000003, 0x000000ca, 0x00000036, 0x00060041, 0x0000000b,
    0x000000cb, 0x00000017, 0x0000001d, 0x000000c9, 0x0003003e, 0x000000cb, 0x000000ca, 0x000200f9,
    0x00000032, 0x000200f8, 0x00000032, 0x0004003d, 0x00000003, 0x000000cc, 0x0000002f, 0x00050080,
    0x00000003, 0x000000cd, 0x000000cc, 0x00000022, 0x0003003e, 0x0000002f, 0x000000cd, 0x000200f9,
    0x00000030, 0x000200f8, 0x00000033, 0x0004003d, 0x00000003, 0x000000ce, 0x0000002d, 0x00060041,
    0x0000000b, 0x000000cf, 0x0000001a, 0x0000001d, 0x0000001f, 0x0003003e, 0x000000cf, 0x000000ce,
    0x000100fd, 0x00010038,
];

pub const SPIRV_SHA256_PAGES: &[u32] = &[
    0x07230203, 0x00010000, 0x00000000, 0x00000251, 0x00000000, 0x00020011, 0x00000001, 0x0003000e,
    0x00000000, 0x00000001, 0x0006000f, 0x00000005, 0x00000015, 0x6e69616d, 0x00000000, 0x00000009,
    0x00060010, 0x00000015, 0x00000011, 0x00000040, 0x00000001, 0x00000001, 0x00040047, 0x00000009,
    0x0000000b, 0x0000001c, 0x00040047, 0x0000000a, 0x00000006, 0x00000004, 0x00030047, 0x0000000c,
    0x00000003, 0x00050048, 0x0000000c, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x0000000e,
    0x00000022, 0x00000000, 0x00040047, 0x0000000e, 0x00000021, 0x00000000, 0x00030047, 0x0000000f,
    0x00000003, 0x00050048, 0x0000000f, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000011,
    0x00000022, 0x00000000, 0x00040047, 0x00000011, 0x00000021, 0x00000001, 0x00030047, 0x00000012,
    0x00000003, 0x00050048, 0x00000012, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000014,
    0x00000022, 0x00000000, 0x00040047, 0x00000014, 0x00000021, 0x00000002, 0x00020013, 0x00000001,
    0x00020014, 0x00000002, 0x00040015, 0x00000003, 0x00000020, 0x00000000, 0x00030021, 0x00000004,
    0x00000001, 0x00040020, 0x00000005, 0x00000007, 0x00000003, 0x00040017, 0x00000006, 0x00000003,
    0x00000003, 0x00040020, 0x00000007, 0x00000001, 0x00000006, 0x00040020, 0x00000008, 0x00000001,
    0x00000003, 0x0003001d, 0x0000000a, 0x00000003, 0x00040020, 0x0000000b, 0x00000002, 0x00000003,
    0x0003001e, 0x0000000c, 0x0000000a, 0x00040020, 0x0000000d, 0x00000002, 0x0000000c, 0x0003001e,
    0x0000000f, 0x0000000a, 0x00040020, 0x00000010, 0x00000002, 0x0000000f, 0x0003001e, 0x00000012,
    0x0000000a, 0x00040020, 0x00000013, 0x00000002, 0x00000012, 0x0004002b, 0x00000003, 0x00000017,
    0x00000000, 0x0004002b, 0x00000003, 0x0000001c, 0x00000001, 0x0004002b, 0x00000003, 0x00000022,
    0x00001000, 0x0004002b, 0x00000003, 0x0000002a, 0x00000008, 0x0004002b, 0x00000003, 0x0000002c,
    0x00000048, 0x0004002b, 0x00000003, 0x0000002e, 0x00000006, 0x0004002b, 0x00000003, 0x00000030,
    0x00000040, 0x0004001c, 0x00000031, 0x00000003, 0x00000030, 0x00040020, 0x00000032, 0x00000007,
    0x00000031, 0x0004002b, 0x00000003, 0x00000034, 0x428a2f98, 0x0004002b, 0x00000003, 0x00000036,
    0x71374491, 0x0004002b, 0x00000003, 0x00000038, 0x00000002, 0x0004002b, 0x00000003, 0x00000039,
    0xb5c0fbcf, 0x0004002b, 0x00000003, 0x0000003b, 0x00000003, 0x0004002b, 0x00000003, 0x0000003c,
    0xe9b5dba5, 0x0004002b, 0x00000003, 0x0000003e, 0x00000004, 0x0004002b, 0x00000003, 0x0000003f,
    0x3956c25b, 0x0004002b, 0x00000003, 0x00000041, 0x00000005, 0x0004002b, 0x00000003, 0x00000042,
    0x59f111f1, 0x0004002b, 0x00000003, 0x00000044, 0x923f82a4, 0x0004002b, 0x00000003, 0x00000046,
    0x00000007, 0x0004002b, 0x00000003, 0x00000047, 0xab1c5ed5, 0x0004002b, 0x00000003, 0x00000049,
    0xd807aa98, 0x0004002b, 0x00000003, 0x0000004b, 0x00000009, 0x0004002b, 0x00000003, 0x0000004c,
    0x12835b01, 0x0004002b, 0x00000003, 0x0000004e, 0x0000000a, 0x0004002b, 0x00000003, 0x0000004f,
    0x243185be, 0x0004002b, 0x00000003, 0x00000051, 0x0000000b, 0x0004002b, 0x00000003, 0x00000052,
    0x550c7dc3, 0x0004002b, 0x00000003, 0x00000054, 0x0000000c, 0x0004002b, 0x00000003, 0x00000055,
    0x72be5d74, 0x0004002b, 0x00000003, 0x00000057, 0x0000000d, 0x0004002b, 0x00000003, 0x00000058,
    0x80deb1fe, 0x0004002b, 0x00000003, 0x0000005a, 0x0000000e, 0x0004002b, 0x00000003, 0x0000005b,
    0x9bdc06a7, 0x0004002b, 0x00000003, 0x0000005d, 0x0000000f, 0x0004002b, 0x00000003, 0x0000005e,
    0xc19bf174, 0x0004002b, 0x00000003, 0x00000060, 0x00000010, 0x0004002b, 0x00000003, 0x00000061,
    0xe49b69c1, 0x0004002b, 0x00000003, 0x00000063, 0x00000011, 0x0004002b, 0x00000003, 0x00000064,
    0xefbe4786, 0x0004002b, 0x00000003, 0x00000066, 0x00000012, 0x0004002b, 0x00000003, 0x00000067,
    0x0fc19dc6, 0x0004002b, 0x00000003, 0x00000069, 0x00000013, 0x0004002b, 0x00000003, 0x0000006a,
    0x240ca1cc, 0x0004002b, 0x00000003, 0x0000006c, 0x00000014, 0x0004002b, 0x00000003, 0x0000006d,
    0x2de92c6f, 0x0004002b, 0x00000003, 0x0000006f, 0x00000015, 0x0004002b, 0x00000003, 0x00000070,
    0x4a7484aa, 0x0004002b, 0x00000003, 0x00000072, 0x00000016, 0x0004002b, 0x00000003, 0x00000073,
    0x5cb0a9dc, 0x0004002b, 0x00000003, 0x00000075, 0x00000017, 0x0004002b, 0x00000003, 0x00000076,
    0x76f988da, 0x0004002b, 0x00000003, 0x00000078, 0x00000018, 0x0004002b, 0x00000003, 0x00000079,
    0x983e5152, 0x0004002b, 0x00000003, 0x0000007b, 0x00000019, 0x0004002b, 0x00000003, 0x0000007c,
    0xa831c66d, 0x0004002b, 0x00000003, 0x0000007e, 0x0000001a, 0x0004002b, 0x00000003, 0x0000007f,
    0xb00327c8, 0x0004002b, 0x00000003, 0x00000081, 0x0000001b, 0x0004002b, 0x00000003, 0x00000082,
    0xbf597fc7, 0x0004002b, 0x00000003, 0x00000084, 0x0000001c, 0x0004002b, 0x00000003, 0x00000085,
    0xc6e00bf3, 0x0004002b, 0x00000003, 0x00000087, 0x0000001d, 0x0004002b, 0x00000003, 0x00000088,
    0xd5a79147, 0x0004002b, 0x00000003, 0x0000008a, 0x0000001e, 0x0004002b, 0x00000003, 0x0000008b,
    0x06ca6351, 0x0004002b, 0x00000003, 0x0000008d, 0x0000001f, 0x0004002b, 0x00000003, 0x0000008e,
    0x14292967, 0x0004002b, 0x00000003, 0x00000090, 0x00000020, 0x0004002b, 0x00000003, 0x00000091,
    0x27b70a85, 0x0004002b, 0x00000003, 0x00000093, 0x00000021, 0x0004002b, 0x00000003, 0x00000094,
    0x2e1b2138, 0x0004002b, 0x00000003, 0x00000096, 0x00000022, 0x0004002b, 0x00000003, 0x00000097,
    0x4d2c6dfc, 0x0004002b, 0x00000003, 0x00000099, 0x00000023, 0x0004002b, 0x00000003, 0x0000009a,
    0x53380d13, 0x0004002b, 0x00000003, 0x0000009c, 0x00000024, 0x0004002b, 0x00000003, 0x0000009d,
    0x650a7354, 0x0004002b, 0x00000003, 0x0000009f, 0x00000025, 0x0004002b, 0x00000003, 0x000000a0,
    0x766a0abb, 0x0004002b, 0x00000003, 0x000000a2, 0x00000026, 0x0004002b, 0x00000003, 0x000000a3,
    0x81c2c92e, 0x0004002b, 0x00000003, 0x000000a5, 0x00000027, 0x0004002b, 0x00000003, 0x000000a6,
    0x92722c85, 0x0004002b, 0x00000003, 0x000000a8, 0x00000028, 0x0004002b, 0x00000003, 0x000000a9,
    0xa2bfe8a1, 0x0004002b, 0x00000003, 0x000000ab, 0x00000029, 0x0004002b, 0x00000003, 0x000000ac,
    0xa81a664b, 0x0004002b, 0x00000003, 0x000000ae, 0x0000002a, 0x0004002b, 0x00000003, 0x000000af,
    0xc24b8b70, 0x0004002b, 0x00000003, 0x000000b1, 0x0000002b, 0x0004002b, 0x00000003, 0x000000b2,
    0xc76c51a3, 0x0004002b, 0x00000003, 0x000000b4, 0x0000002c, 0x0004002b, 0x00000003, 0x000000b5,
    0xd192e819, 0x0004002b, 0x00000003, 0x000000b7, 0x0000002d, 0x0004002b, 0x00000003, 0x000000b8,
    0xd6990624, 0x0004002b, 0x00000003, 0x000000ba, 0x0000002e, 0x0004002b, 0x00000003, 0x000000bb,
    0xf40e3585, 0x0004002b, 0x00000003, 0x000000bd, 0x0000002f, 0x0004002b, 0x00000003, 0x000000be,
    0x106aa070, 0x0004002b, 0x00000003, 0x000000c0, 0x00000030, 0x0004002b, 0x00000003, 0x000000c1,
    0x19a4c116, 0x0004002b, 0x00000003, 0x000000c3, 0x00000031, 0x0004002b, 0x00000003, 0x000000c4,
    0x1e376c08, 0x0004002b, 0x00000003, 0x000000c6, 0x00000032, 0x0004002b, 0x00000003, 0x000000c7,
    0x2748774c, 0x0004002b, 0x00000003, 0x000000c9, 0x00000033, 0x0004002b, 0x00000003, 0x000000ca,
    0x34b0bcb5, 0x0004002b, 0x00000003, 0x000000cc, 0x00000034, 0x0004002b, 0x00000003, 0x000000cd,
    0x391c0cb3, 0x0004002b, 0x00000003, 0x000000cf, 0x00000035, 0x0004002b, 0x00000003, 0x000000d0,
    0x4ed8aa4a, 0x0004002b, 0x00000003, 0x000000d2, 0x00000036, 0x0004002b, 0x00000003, 0x000000d3,
    0x5b9cca4f, 0x0004002b, 0x00000003, 0x000000d5, 0x00000037, 0x0004002b, 0x00000003, 0x000000d6,
    0x682e6ff3, 0x0004002b, 0x00000003, 0x000000d8, 0x00000038, 0x0004002b, 0x00000003, 0x000000d9,
    0x748f82ee, 0x0004002b, 0x00000003, 0x000000db, 0x00000039, 0x0004002b, 0x00000003, 0x000000dc,
    0x78a5636f, 0x0004002b, 0x00000003, 0x000000de, 0x0000003a, 0x0004002b, 0x00000003, 0x000000df,
    0x84c87814, 0x0004002b, 0x00000003, 0x000000e1, 0x0000003b, 0x0004002b, 0x00000003, 0x000000e2,
    0x8cc70208, 0x0004002b, 0x00000003, 0x000000e4, 0x0000003c, 0x0004002b, 0x00000003, 0x000000e5,
    0x90befffa, 0x0004002b, 0x00000003, 0x000000e7, 0x0000003d, 0x0004002b, 0x00000003, 0x000000e8,
    0xa4506ceb, 0x0004002b, 0x00000003, 0x000000ea, 0x0000003e, 0x0004002b, 0x00000003, 0x000000eb,
    0xbef9a3f7, 0x0004002b, 0x00000003, 0x000000ed, 0x0000003f, 0x0004002b, 0x00000003, 0x000000ee,
    0xc67178f2, 0x0004001c, 0x000000f0, 0x00000003, 0x00000030, 0x00040020, 0x000000f1, 0x00000007,
    0x000000f0, 0x0004002b, 0x00000003, 0x000000f4, 0x6a09e667, 0x0004002b, 0x00000003, 0x000000f6,
    0xbb67ae85, 0x0004002b, 0x00000003, 0x000000f8, 0x3c6ef372, 0x0004002b, 0x00000003, 0x000000fa,
    0xa54ff53a, 0x0004002b, 0x00000003, 0x000000fc, 0x510e527f, 0x0004002b, 0x00000003, 0x000000fe,
    0x9b05688c, 0x0004002b, 0x00000003, 0x00000100, 0x1f83d9ab, 0x0004002b, 0x00000003, 0x00000102,
    0x5be0cd19, 0x0004002b, 0x00000003, 0x00000128, 0x000000ff, 0x0004002b, 0x00000003, 0x00000133,
    0x00000080, 0x0004003b, 0x00000007, 0x00000009, 0x00000001, 0x0004003b, 0x0000000d, 0x0000000e,
    0x00000002, 0x0004003b, 0x00000010, 0x00000011, 0x00000002, 0x0004003b, 0x00000013, 0x00000014,
    0x00000002, 0x00050036, 0x00000001, 0x00000015, 0x00000000, 0x00000004, 0x000200f8, 0x00000016,
    0x0004003b, 0x00000032, 0x00000033, 0x00000007, 0x0004003b, 0x000000f1, 0x000000f2, 0x00000007,
    0x0004003b, 0x00000005, 0x000000f3, 0x00000007, 0x0004003b, 0x00000005, 0x000000f5, 0x00000007,
    0x0004003b, 0x00000005, 0x000000f7, 0x00000007, 0x0004003b, 0x00000005, 0x000000f9, 0x00000007,
    0x0004003b, 0x00000005, 0x000000fb, 0x00000007, 0x0004003b, 0x00000005, 0x000000fd, 0x00000007,
    0x0004003b, 0x00000005, 0x000000ff, 0x00000007, 0x0004003b, 0x00000005, 0x00000101, 0x00000007,
    0x0004003b, 0x00000005, 0x00000103, 0x00000007, 0x0004003b, 0x00000005, 0x0000010d, 0x00000007,
    0x0004003b, 0x00000005, 0x00000114, 0x00000007, 0x0004003b, 0x00000005, 0x00000115, 0x00000007,
    0x0004003b, 0x00000005, 0x00000140, 0x00000007, 0x0004003b, 0x00000005, 0x0000016b, 0x00000007,
    0x0004003b, 0x00000005, 0x0000016c, 0x00000007, 0x0004003b, 0x00000005, 0x0000016d, 0x00000007,
    0x0004003b, 0x00000005, 0x0000016e, 0x00000007, 0x0004003b, 0x00000005, 0x0000016f, 0x00000007,
    0x0004003b, 0x00000005, 0x00000170, 0x00000007, 0x0004003b, 0x00000005, 0x00000171, 0x00000007,
    0x0004003b, 0x00000005, 0x00000172, 0x00000007, 0x0004003b, 0x00000005, 0x0000017b, 0x00000007,
    0x00050041, 0x00000008, 0x00000018, 0x00000009, 0x00000017, 0x0004003d, 0x00000003, 0x00000019,
    0x00000018, 0x00060041, 0x0000000b, 0x0000001a, 0x0000000e, 0x00000017, 0x00000017, 0x0004003d,
    0x00000003, 0x0000001b, 0x0000001a, 0x00060041, 0x0000000b, 0x0000001d, 0x0000000e, 0x00000017,
    0x0000001c, 0x0004003d, 0x00000003, 0x0000001e, 0x0000001d, 0x000500ae, 0x00000002, 0x0000001f,
    0x00000019, 0x0000001e, 0x000300f7, 0x00000021, 0x00000000, 0x000400fa, 0x0000001f, 0x00000020,
    0x00000021, 0x000200f8, 0x00000020, 0x000100fd, 0x000200f8, 0x00000021, 0x00050084, 0x00000003,
    0x00000023, 0x00000019, 0x00000022, 0x000500ae, 0x00000002, 0x00000024, 0x00000023, 0x0000001b,
    0x000300f7, 0x00000026, 0x00000000, 0x000400fa, 0x00000024, 0x00000025, 0x00000026, 0x000200f8,
    0x00000025, 0x000100fd, 0x000200f8, 0x00000026, 0x00050082, 0x00000003, 0x00000027, 0x0000001b,
    0x00000023, 0x000500ac, 0x00000002, 0x00000028, 0x00000027, 0x00000022, 0x000600a9, 0x00000003,
    0x00000029, 0x00000028, 0x00000022, 0x00000027, 0x00050084, 0x00000003, 0x0000002b, 0x00000029,
    0x0000002a, 0x00050080, 0x00000003, 0x0000002d, 0x00000029, 0x0000002c, 0x000500c2, 0x00000003,
    0x0000002f, 0x0000002d, 0x0000002e, 0x00050041, 0x00000005, 0x00000035, 0x00000033, 0x00000017,
    0x0003003e, 0x00000035, 0x00000034, 0x00050041, 0x00000005, 0x00000037, 0x00000033, 0x0000001c,
    0x0003003e, 0x00000037, 0x00000036, 0x00050041, 0x00000005, 0x0000003a, 0x00000033, 0x00000038,
    0x0003003e, 0x0000003a, 0x00000039, 0x00050041, 0x00000005, 0x0000003d, 0x00000033, 0x0000003b,
    0x0003003e, 0x0000003d, 0x0000003c, 0x00050041, 0x00000005, 0x00000040, 0x00000033, 0x0000003e,
    0x0003003e, 0x00000040, 0x0000003f, 0x00050041, 0x00000005, 0x00000043, 0x00000033, 0x00000041,
    0x0003003e, 0x00000043, 0x00000042, 0x00050041, 0x00000005, 0x00000045, 0x00000033, 0x0000002e,
    0x0003003e, 0x00000045, 0x00000044, 0x00050041, 0x00000005, 0x00000048, 0x00000033, 0x00000046,
    0x0003003e, 0x00000048, 0x00000047, 0x00050041, 0x00000005, 0x0000004a, 0x00000033, 0x0000002a,
    0x0003003e, 0x0000004a, 0x00000049, 0x00050041, 0x00000005, 0x0000004d, 0x00000033, 0x0000004b,
    0x0003003e, 0x0000004d, 0x0000004c, 0x00050041, 0x00000005, 0x00000050, 0x00000033, 0x0000004e,
    0x0003003e, 0x00000050, 0x0000004f, 0x00050041, 0x00000005, 0x00000053, 0x00000033, 0x00000051,
    0x0003003e, 0x00000053, 0x00000052, 0x00050041, 0x00000005, 0x00000056, 0x00000033, 0x00000054,
    0x0003003e, 0x00000056, 0x00000055, 0x00050041, 0x00000005, 0x00000059, 0x00000033, 0x00000057,
    0x0003003e, 0x00000059, 0x00000058, 0x00050041, 0x00000005, 0x0000005c, 0x00000033, 0x0000005a,
    0x0003003e, 0x0000005c, 0x0000005b, 0x00050041, 0x00000005, 0x0000005f, 0x00000033, 0x0000005d,
    0x0003003e, 0x0000005f, 0x0000005e, 0x00050041, 0x00000005, 0x00000062, 0x00000033, 0x00000060,
    0x0003003e, 0x00000062, 0x00000061, 0x00050041, 0x00000005, 0x00000065, 0x00000033, 0x00000063,
    0x0003003e, 0x00000065, 0x00000064, 0x00050041, 0x00000005, 0x00000068, 0x00000033, 0x00000066,
    0x0003003e, 0x00000068, 0x00000067, 0x00050041, 0x00000005, 0x0000006b, 0x00000033, 0x00000069,
    0x0003003e, 0x0000006b, 0x0000006a, 0x00050041, 0x00000005, 0x0000006e, 0x00000033, 0x0000006c,
    0x0003003e, 0x0000006e, 0x0000006d, 0x00050041, 0x00000005, 0x00000071, 0x00000033, 0x0000006f,
    0x0003003e, 0x00000071, 0x00000070, 0x00050041, 0x00000005, 0x00000074, 0x00000033, 0x00000072,
    0x0003003e, 0x00000074, 0x00000073, 0x00050041, 0x00000005, 0x00000077, 0x00000033, 0x00000075,
    0x0003003e, 0x00000077, 0x00000076, 0x00050041, 0x00000005, 0x0000007a, 0x00000033, 0x00000078,
    0x0003003e, 0x0000007a, 0x00000079, 0x00050041, 0x00000005, 0x0000007d, 0x00000033, 0x0000007b,
    0x0003003e, 0x0000007d, 0x0000007c, 0x00050041, 0x00000005, 0x00000080, 0x00000033, 0x0000007e,
    0x0003003e, 0x00000080, 0x0000007f, 0x00050041, 0x00000005, 0x00000083, 0x00000033, 0x00000081,
    0x0003003e, 0x00000083, 0x00000082, 0x00050041, 0x00000005, 0x00000086, 0x00000033, 0x00000084,
    0x0003003e, 0x00000086, 0x00000085, 0x00050041, 0x00000005, 0x00000089, 0x00000033, 0x00000087,
    0x0003003e, 0x00000089, 0x00000088, 0x00050041, 0x00000005, 0x0000008c, 0x00000033, 0x0000008a,
    0x0003003e, 0x0000008c, 0x0000008b, 0x00050041, 0x00000005, 0x0000008f, 0x00000033, 0x0000008d,
    0x0003003e, 0x0000008f, 0x0000008e, 0x00050041, 0x00000005, 0x00000092, 0x00000033, 0x00000090,
    0x0003003e, 0x00000092, 0x00000091, 0x00050041, 0x00000005, 0x00000095, 0x00000033, 0x00000093,
    0x0003003e, 0x00000095, 0x00000094, 0x00050041, 0x00000005, 0x00000098, 0x00000033, 0x00000096,
    0x0003003e, 0x00000098, 0x00000097, 0x00050041, 0x00000005, 0x0000009b, 0x00000033, 0x00000099,
    0x0003003e, 0x0000009b, 0x0000009a, 0x00050041, 0x00000005, 0x0000009e, 0x00000033, 0x0000009c,
    0x0003003e, 0x0000009e, 0x0000009d, 0x00050041, 0x00000005, 0x000000a1, 0x00000033, 0x0000009f,
    0x0003003e, 0x000000a1, 0x000000a0, 0x00050041, 0x00000005, 0x000000a4, 0x00000033, 0x000000a2,
    0x0003003e, 0x000000a4, 0x000000a3, 0x00050041, 0x00000005, 0x000000a7, 0x00000033, 0x000000a5,
    0x0003003e, 0x000000a7, 0x000000a6, 0x00050041, 0x00000005, 0x000000aa, 0x00000033, 0x000000a8,
    0x0003003e, 0x000000aa, 0x000000a9, 0x00050041, 0x00000005, 0x000000ad, 0x00000033, 0x000000ab,
    0x0003003e, 0x000000ad, 0x000000ac, 0x00050041, 0x00000005, 0x000000b0, 0x00000033, 0x000000ae,
    0x0003003e, 0x000000b0, 0x000000af, 0x00050041, 0x00000005, 0x000000b3, 0x00000033, 0x000000b1,
    0x0003003e, 0x000000b3, 0x000000b2, 0x00050041, 0x00000005, 0x000000b6, 0x00000033, 0x000000b4,
    0x0003003e, 0x000000b6, 0x000000b5, 0x00050041, 0x00000005, 0x000000b9, 0x00000033, 0x000000b7,
    0x0003003e, 0x000000b9, 0x000000b8, 0x00050041, 0x00000005, 0x000000bc, 0x00000033, 0x000000ba,
    0x0003003e, 0x000000bc, 0x000000bb, 0x00050041, 0x00000005, 0x000000bf, 0x00000033, 0x000000bd,
    0x0003003e, 0x000000bf, 0x000000be, 0x00050041, 0x00000005, 0x000000c2, 0x00000033, 0x000000c0,
    0x0003003e, 0x000000c2, 0x000000c1, 0x00050041, 0x00000005, 0x000000c5, 0x00000033, 0x000000c3,
    0x0003003e, 0x000000c5, 0x000000c4, 0x00050041, 0x00000005, 0x000000c8, 0x00000033, 0x000000c6,
    0x0003003e, 0x000000c8, 0x000000c7, 0x00050041, 0x00000005, 0x000000cb, 0x00000033, 0x000000c9,
    0x0003003e, 0x000000cb, 0x000000ca, 0x00050041, 0x00000005, 0x000000ce, 0x00000033, 0x000000cc,
    0x0003003e, 0x000000ce, 0x000000cd, 0x00050041, 0x00000005, 0x000000d1, 0x00000033, 0x000000cf,
    0x0003003e, 0x000000d1, 0x000000d0, 0x00050041, 0x00000005, 0x000000d4, 0x00000033, 0x000000d2,
    0x0003003e, 0x000000d4, 0x000000d3, 0x00050041, 0x00000005, 0x000000d7, 0x00000033, 0x000000d5,
    0x0003003e, 0x000000d7, 0x000000d6, 0x00050041, 0x00000005, 0x000000da, 0x00000033, 0x000000d8,
    0x0003003e, 0x000000da, 0x000000d9, 0x00050041, 0x00000005, 0x000000dd, 0x00000033, 0x000000db,
    0x0003003e, 0x000000dd, 0x000000dc, 0x00050041, 0x00000005, 0x000000e0, 0x00000033, 0x000000de,
    0x0003003e, 0x000000e0, 0x000000df, 0x00050041, 0x00000005, 0x000000e3, 0x00000033, 0x000000e1,
    0x0003003e, 0x000000e3, 0x000000e2, 0x00050041, 0x00000005, 0x000000e6, 0x00000033, 0x000000e4,
    0x0003003e, 0x000000e6, 0x000000e5, 0x00050041, 0x00000005, 0x000000e9, 0x00000033, 0x000000e7,
    0x0003003e, 0x000000e9, 0x000000e8, 0x00050041, 0x00000005, 0x000000ec, 0x00000033, 0x000000ea,
    0x0003003e, 0x000000ec, 0x000000eb, 0x00050041, 0x00000005, 0x000000ef, 0x00000033, 0x000000ed,
    0x0003003e, 0x000000ef, 0x000000ee, 0x0003003e, 0x000000f3, 0x000000f4, 0x0003003e, 0x000000f5,
    0x000000f6, 0x0003003e, 0x000000f7, 0x000000f8, 0x0003003e, 0x000000f9, 0x000000fa, 0x0003003e,
    0x000000fb, 0x000000fc, 0x0003003e, 0x000000fd, 0x000000fe, 0x0003003e, 0x000000ff, 0x00000100,
    0x0003003e, 0x00000101, 0x00000102, 0x0003003e, 0x00000103, 0x00000017, 0x000200f9, 0x00000104,
    0x000200f8, 0x00000104, 0x0004003d, 0x00000003, 0x00000108, 0x00000103, 0x000500b0, 0x00000002,
    0x00000109, 0x00000108, 0x0000002f, 0x000400f6, 0x00000107, 0x00000106, 0x00000000, 0x000400fa,
    0x00000109, 0x00000105, 0x00000107, 0x000200f8, 0x00000105, 0x00050084, 0x00000003, 0x0000010a,
    0x00000108, 0x00000030, 0x00050080, 0x00000003, 0x0000010b, 0x00000108, 0x0000001c, 0x000500aa,
    0x00000002, 0x0000010c, 0x0000010b, 0x0000002f, 0x0003003e, 0x0000010d, 0x00000017, 0x000200f9,
    0x0000010e, 0x000200f8, 0x0000010e, 0x0004003d, 0x00000003, 0x00000112, 0x0000010d, 0x000500b0,
    0x00000002, 0x00000113, 0x00000112, 0x00000060, 0x000400f6, 0x00000111, 0x00000110, 0x00000000,
    0x000400fa, 0x00000113, 0x0000010f, 0x00000111, 0x000200f8, 0x0000010f, 0x0003003e, 0x00000114,
    0x00000017, 0x0003003e, 0x00000115, 0x00000017, 0x000200f9, 0x00000116, 0x000200f8, 0x00000116,
    0x0004003d, 0x00000003, 0x0000011a, 0x00000115, 0x000500b0, 0x00000002, 0x0000011b, 0x0000011a,
    0x0000003e, 0x000400f6, 0x00000119, 0x00000118, 0x00000000, 0x000400fa, 0x0000011b, 0x00000117,
    0x00000119, 0x000200f8, 0x00000117, 0x00050084, 0x00000003, 0x0000011c, 0x00000112, 0x0000003e,
    0x00050080, 0x00000003, 0x0000011d, 0x0000011c, 0x0000011a, 0x00050080, 0x00000003, 0x0000011e,
    0x0000010a, 0x0000011d, 0x000500b0, 0x00000002, 0x0000011f, 0x0000011e, 0x00000029, 0x00050080,
    0x00000003, 0x00000120, 0x00000023, 0x0000011e, 0x000600a9, 0x00000003, 0x00000121, 0x0000011f,
    0x00000120, 0x00000023, 0x000500c2, 0x00000003, 0x00000122, 0x00000121, 0x00000038, 0x00060041,
    0x0000000b, 0x00000123, 0x00000011, 0x00000017, 0x00000122, 0x0004003d, 0x00000003, 0x00000124,
    0x00000123, 0x000500c7, 0x00000003, 0x00000125, 0x00000121, 0x0000003b, 0x00050084, 0x00000003,
    0x00000126, 0x00000125, 0x0000002a, 0x000500c2, 0x00000003, 0x00000127, 0x00000124, 0x00000126,
    0x000500c7, 0x00000003, 0x00000129, 0x00000127, 0x00000128, 0x000500aa, 0x00000002, 0x0000012a,
    0x0000011e, 0x00000029, 0x00050080, 0x00000003, 0x0000012b, 0x0000010a, 0x000000e4, 0x000500ae,
    0x00000002, 0x0000012c, 0x0000011e, 0x0000012b, 0x000500a7, 0x00000002, 0x0000012d, 0x0000010c,
    0x0000012c, 0x00050080, 0x00000003, 0x0000012e, 0x0000010a, 0x000000ed, 0x00050082, 0x00000003,
    0x0000012f, 0x0000012e, 0x0000011e, 0x00050084, 0x00000003, 0x00000130, 0x0000012f, 0x0000002a,
    0x000500c2, 0x00000003, 0x00000131, 0x0000002b, 0x00000130, 0x000500c7, 0x00000003, 0x00000132,
    0x00000131, 0x00000128, 0x000600a9, 0x00000003, 0x00000134, 0x0000012d, 0x00000132, 0x00000017,
    0x000600a9, 0x00000003, 0x00000135, 0x0000012a, 0x00000133, 0x00000134, 0x000600a9, 0x00000003,
    0x00000136, 0x0000011f, 0x00000129, 0x00000135, 0x0004003d, 0x00000003, 0x00000137, 0x00000114,
    0x000500c4, 0x00000003, 0x00000138, 0x00000137, 0x0000002a, 0x000500c5, 0x00000003, 0x00000139,
    0x00000138, 0x00000136, 0x0003003e, 0x00000114, 0x00000139, 0x000200f9, 0x00000118, 0x000200f8,
    0x00000118, 0x0004003d, 0x00000003, 0x0000013a, 0x00000115, 0x00050080, 0x00000003, 0x0000013b,
    0x0000013a, 0x0000001c, 0x0003003e, 0x00000115, 0x0000013b, 0x000200f9, 0x00000116, 0x000200f8,
    0x00000119, 0x0004003d, 0x00000003, 0x0000013c, 0x00000114, 0x00050041, 0x00000005, 0x0000013d,
    0x000000f2, 0x00000112, 0x0003003e, 0x0000013d, 0x0000013c, 0x000200f9, 0x00000110, 0x000200f8,
    0x00000110, 0x0004003d, 0x00000003, 0x0000013e, 0x0000010d, 0x00050080, 0x00000003, 0x0000013f,
    0x0000013e, 0x0000001c, 0x0003003e, 0x0000010d, 0x0000013f, 0x000200f9, 0x0000010e, 0x000200f8,
    0x00000111, 0x0003003e, 0x00000140, 0x00000060, 0x000200f9, 0x00000141, 0x000200f8, 0x00000141,
    0x0004003d, 0x00000003, 0x00000145, 0x00000140, 0x000500b0, 0x00000002, 0x00000146, 0x00000145,
    0x00000030, 0x000400f6, 0x00000144, 0x00000143, 0x00000000, 0x000400fa, 0x00000146, 0x00000142,
    0x00000144, 0x000200f8, 0x00000142, 0x00050082, 0x00000003, 0x00000147, 0x00000145, 0x0000005d,
    0x00050041, 0x00000005, 0x00000148, 0x000000f2, 0x00000147, 0x0004003d, 0x00000003, 0x00000149,
    0x00000148, 0x00050082, 0x00000003, 0x0000014a, 0x00000145, 0x00000038, 0x00050041, 0x00000005,
    0x0000014b, 0x000000f2, 0x0000014a, 0x0004003d, 0x00000003, 0x0000014c, 0x0000014b, 0x00050082,
    0x00000003, 0x0000014d, 0x00000145, 0x00000060, 0x00050041, 0x00000005, 0x0000014e, 0x000000f2,
    0x0000014d, 0x0004003d, 0x00000003, 0x0000014f, 0x0000014e, 0x00050082, 0x00000003, 0x00000150,
    0x00000145, 0x00000046, 0x00050041, 0x00000005, 0x00000151, 0x000000f2, 0x00000150, 0x0004003d,
    0x00000003, 0x00000152, 0x00000151, 0x000500c2, 0x00000003, 0x00000153, 0x00000149, 0x00000046,
    0x000500c4, 0x00000003, 0x00000154, 0x00000149, 0x0000007b, 0x000500c5, 0x00000003, 0x00000155,
    0x00000153, 0x00000154, 0x000500c2, 0x00000003, 0x00000156, 0x00000149, 0x00000066, 0x000500c4,
    0x00000003, 0x00000157, 0x00000149, 0x0000005a, 0x000500c5, 0x00000003, 0x00000158, 0x00000156,
    0x00000157, 0x000500c6, 0x00000003, 0x00000159, 0x00000155, 0x00000158, 0x000500c2, 0x00000003,
    0x0000015a, 0x00000149, 0x0000003b, 0x000500c6, 0x00000003, 0x0000015b, 0x00000159, 0x0000015a,
    0x000500c2, 0x00000003, 0x0000015c, 0x0000014c, 0x00000063, 0x000500c4, 0x00000003, 0x0000015d,
    0x0000014c, 0x0000005d, 0x000500c5, 0x00000003, 0x0000015e, 0x0000015c, 0x0000015d, 0x000500c2,
    0x00000003, 0x0000015f, 0x0000014c, 0x00000069, 0x000500c4, 0x00000003, 0x00000160, 0x0000014c,
    0x00000057, 0x000500c5, 0x00000003, 0x00000161, 0x0000015f, 0x00000160, 0x000500c6, 0x00000003,
    0x00000162, 0x0000015e, 0x00000161, 0x000500c2, 0x00000003, 0x00000163, 0x0000014c, 0x0000004e,
    0x000500c6, 0x00000003, 0x00000164, 0x00000162, 0x00000163, 0x00050080, 0x00000003, 0x00000165,
    0x0000014f, 0x0000015b, 0x00050080, 0x00000003, 0x00000166, 0x00000152, 0x00000164, 0x00050080,
    0x00000003, 0x00000167, 0x00000165, 0x00000166, 0x00050041, 0x00000005, 0x00000168, 0x000000f2,
    0x00000145, 0x0003003e, 0x00000168, 0x00000167, 0x000200f9, 0x00000143, 0x000200f8, 0x00000143,
    0x0004003d, 0x00000003, 0x00000169, 0x00000140, 0x00050080, 0x00000003, 0x0000016a, 0x00000169,
    0x0000001c, 0x0003003e, 0x00000140, 0x0000016a, 0x000200f9, 0x00000141, 0x000200f8, 0x00000144,
    0x0004003d, 0x00000003, 0x00000173, 0x000000f3, 0x0003003e, 0x0000016b, 0x00000173, 0x0004003d,
    0x00000003, 0x00000174, 0x000000f5, 0x0003003e, 0x0000016c, 0x00000174, 0x0004003d, 0x00000003,
    0x00000175, 0x000000f7, 0x0003003e, 0x0000016d, 0x00000175, 0x0004003d, 0x00000003, 0x00000176,
    0x000000f9, 0x0003003e, 0x0000016e, 0x00000176, 0x0004003d, 0x00000003, 0x00000177, 0x000000fb,
    0x0003003e, 0x0000016f, 0x00000177, 0x0004003d, 0x00000003, 0x00000178, 0x000000fd, 0x0003003e,
    0x00000170, 0x00000178, 0x0004003d, 0x00000003, 0x00000179, 0x000000ff, 0x0003003e, 0x00000171,
    0x00000179, 0x0004003d, 0x00000003, 0x0000017a, 0x00000101, 0x0003003e, 0x00000172, 0x0000017a,
    0x0003003e, 0x0000017b, 0x00000017, 0x000200f9, 0x0000017c, 0x000200f8, 0x0000017c, 0x0004003d,
    0x00000003, 0x00000180, 0x0000017b, 0x000500b0, 0x00000002, 0x00000181, 0x00000180, 0x00000030,
    0x000400f6, 0x0000017f, 0x0000017e, 0x00000000, 0x000400fa, 0x00000181, 0x0000017d, 0x0000017f,
    0x000200f8, 0x0000017d, 0x0004003d, 0x00000003, 0x00000182, 0x0000016b, 0x0004003d, 0x00000003,
    0x00000183, 0x0000016c, 0x0004003d, 0x00000003, 0x00000184, 0x0000016d, 0x0004003d, 0x00000003,
    0x00000185, 0x0000016e, 0x0004003d, 0x00000003, 0x00000186, 0x0000016f, 0x0004003d, 0x00000003,
    0x00000187, 0x00000170, 0x0004003d, 0x00000003, 0x00000188, 0x00000171, 0x0004003d, 0x00000003,
    0x00000189, 0x00000172, 0x000500c2, 0x00000003, 0x0000018a, 0x00000186, 0x0000002e, 0x000500c4,
    0x00000003, 0x0000018b, 0x00000186, 0x0000007e, 0x000500c5, 0x00000003, 0x0000018c, 0x0000018a,
    0x0000018b, 0x000500c2, 0x00000003, 0x0000018d, 0x00000186, 0x00000051, 0x000500c4, 0x00000003,
    0x0000018e, 0x00000186, 0x0000006f, 0x000500c5, 0x00000003, 0x0000018f, 0x0000018d, 0x0000018e,
    0x000500c6, 0x00000003, 0x00000190, 0x0000018c, 0x0000018f, 0x000500c2, 0x00000003, 0x00000191,
    0x00000186, 0x0000007b, 0x000500c4, 0x00000003, 0x00000192, 0x00000186, 0x00000046, 0x000500c5,
    0x00000003, 0x00000193, 0x00000191, 0x00000192, 0x000500c6, 0x00000003, 0x00000194, 0x00000190,
    0x00000193, 0x000500c7, 0x00000003, 0x00000195, 0x00000186, 0x00000187, 0x000400c8, 0x00000003,
    0x00000196, 0x00000186, 0x000500c7, 0x00000003, 0x00000197, 0x00000196, 0x00000188, 0x000500c6,
    0x00000003, 0x00000198, 0x00000195, 0x00000197, 0x00050041, 0x00000005, 0x00000199, 0x00000033,
    0x00000180, 0x0004003d, 0x00000003, 0x0000019a, 0x00000199, 0x00050041, 0x00000005, 0x0000019b,
    0x000000f2, 0x00000180, 0x0004003d, 0x00000003, 0x0000019c, 0x0000019b, 0x00050080, 0x00000003,
    0x0000019d, 0x00000189, 0x00000194, 0x00050080, 0x00000003, 0x0000019e, 0x00000198, 0x0000019a,
    0x00050080, 0x00000003, 0x0000019f, 0x0000019d, 0x0000019e, 0x00050080, 0x00000003, 0x000001a0,
    0x0000019f, 0x0000019c, 0x000500c2, 0x00000003, 0x000001a1, 0x00000182, 0x00000038, 0x000500c4,
    0x00000003, 0x000001a2, 0x00000182, 0x0000008a, 0x000500c5, 0x00000003, 0x000001a3, 0x000001a1,
    0x000001a2, 0x000500c2, 0x00000003, 0x000001a4, 0x00000182, 0x00000057, 0x000500c4, 0x00000003,
    0x000001a5, 0x00000182, 0x00000069, 0x000500c5, 0x00000003, 0x000001a6, 0x000001a4, 0x000001a5,
    0x000500c6, 0x00000003, 0x000001a7, 0x000001a3, 0x000001a6, 0x000500c2, 0x00000003, 0x000001a8,
    0x00000182, 0x00000072, 0x000500c4, 0x00000003, 0x000001a9, 0x00000182, 0x0000004e, 0x000500c5,
    0x00000003, 0x000001aa, 0x000001a8, 0x000001a9, 0x000500c6, 0x00000003, 0x000001ab, 0x000001a7,
    0x000001aa, 0x000500c7, 0x00000003, 0x000001ac, 0x00000182, 0x00000183, 0x000500c7, 0x00000003,
    0x000001ad, 0x00000182, 0x00000184, 0x000500c6, 0x00000003, 0x000001ae, 0x000001ac, 0x000001ad,
    0x000500c7, 0x00000003, 0x000001af, 0x00000183, 0x00000184, 0x000500c6, 0x00000003, 0x000001b0,
    0x000001ae, 0x000001af, 0x00050080, 0x00000003, 0x000001b1, 0x000001ab, 0x000001b0, 0x0003003e,
    0x00000172, 0x00000188, 0x0003003e, 0x00000171, 0x00000187, 0x0003003e, 0x00000170, 0x00000186,
    0x00050080, 0x00000003, 0x000001b2, 0x00000185, 0x000001a0, 0x0003003e, 0x0000016f, 0x000001b2,
    0x0003003e, 0x0000016e, 0x00000184, 0x0003003e, 0x0000016d, 0x00000183, 0x0003003e, 0x0000016c,
    0x00000182, 0x00050080, 0x00000003, 0x000001b3, 0x000001a0, 0x000001b1, 0x0003003e, 0x0000016b,
    0x000001b3, 0x000200f9, 0x0000017e, 0x000200f8, 0x0000017e, 0x0004003d, 0x00000003, 0x000001b4,
    0x0000017b, 0x00050080, 0x00000003, 0x000001b5, 0x000001b4, 0x0000001c, 0x0003003e, 0x0000017b,
    0x000001b5, 0x000200f9, 0x0000017c, 0x000200f8, 0x0000017f, 0x0004003d, 0x00000003, 0x000001b6,
    0x000000f3, 0x0004003d, 0x00000003, 0x000001b7, 0x0000016b, 0x00050080, 0x00000003, 0x000001b8,
    0x000001b6, 0x000001b7, 0x0003003e, 0x000000f3, 0x000001b8, 0x0004003d, 0x00000003, 0x000001b9,
    0x000000f5, 0x0004003d, 0x00000003, 0x000001ba, 0x0000016c, 0x00050080, 0x00000003, 0x000001bb,
    0x000001b9, 0x000001ba, 0x0003003e, 0x000000f5, 0x000001bb, 0x0004003d, 0x00000003, 0x000001bc,
    0x000000f7, 0x0004003d, 0x00000003, 0x000001bd, 0x0000016d, 0x00050080, 0x00000003, 0x000001be,
    0x000001bc, 0x000001bd, 0x0003003e, 0x000000f7, 0x000001be, 0x0004003d, 0x00000003, 0x000001bf,
    0x000000f9, 0x0004003d, 0x00000003, 0x000001c0, 0x0000016e, 0x00050080, 0x00000003, 0x000001c1,
    0x000001bf, 0x000001c0, 0x0003003e, 0x000000f9, 0x000001c1, 0x0004003d, 0x00000003, 0x000001c2,
    0x000000fb, 0x0004003d, 0x00000003, 0x000001c3, 0x0000016f, 0x00050080, 0x00000003, 0x000001c4,
    0x000001c2, 0x000001c3, 0x0003003e, 0x000000fb, 0x000001c4, 0x0004003d, 0x00000003, 0x000001c5,
    0x000000fd, 0x0004003d, 0x00000003, 0x000001c6, 0x00000170, 0x00050080, 0x00000003, 0x000001c7,
    0x000001c5, 0x000001c6, 0x0003003e, 0x000000fd, 0x000001c7, 0x0004003d, 0x00000003, 0x000001c8,
    0x000000ff, 0x0004003d, 0x00000003, 0x000001c9, 0x00000171, 0x00050080, 0x00000003, 0x000001ca,
    0x000001c8, 0x000001c9, 0x0003003e, 0x000000ff, 0x000001ca, 0x0004003d, 0x00000003, 0x000001cb,
    0x00000101, 0x0004003d, 0x00000003, 0x000001cc, 0x00000172, 0x00050080, 0x00000003, 0x000001cd,
    0x000001cb, 0x000001cc, 0x0003003e, 0x00000101, 0x000001cd, 0x000200f9, 0x00000106, 0x000200f8,
    0x00000106, 0x0004003d, 0x00000003, 0x000001ce, 0x00000103, 0x00050080, 0x00000003, 0x000001cf,
    0x000001ce, 0x0000001c, 0x0003003e, 0x00000103, 0x000001cf, 0x000200f9, 0x00000104, 0x000200f8,
    0x00000107, 0x00050084, 0x00000003, 0x000001d0, 0x00000019, 0x0000002a, 0x0004003d, 0x00000003,
    0x000001d1, 0x000000f3, 0x000500c2, 0x00000003, 0x000001d2, 0x000001d1, 0x00000078, 0x000500c7,
    0x00000003, 0x000001d3, 0x000001d2, 0x00000128, 0x000500c2, 0x00000003, 0x000001d4, 0x000001d1,
    0x00000060, 0x000500c7, 0x00000003, 0x000001d5, 0x000001d4, 0x00000128, 0x000500c4, 0x00000003,
    0x000001d6, 0x000001d5, 0x0000002a, 0x000500c5, 0x00000003, 0x000001d7, 0x000001d3, 0x000001d6,
    0x000500c2, 0x00000003, 0x000001d8, 0x000001d1, 0x0000002a, 0x000500c7, 0x00000003, 0x000001d9,
    0x000001d8, 0x00000128, 0x000500c4, 0x00000003, 0x000001da, 0x000001d9, 0x00000060, 0x000500c7,
    0x00000003, 0x000001db, 0x000001d1, 0x00000128, 0x000500c4, 0x00000003, 0x000001dc, 0x000001db,
    0x00000078, 0x000500c5, 0x00000003, 0x000001dd, 0x000001da, 0x000001dc, 0x000500c5, 0x00000003,
    0x000001de, 0x000001d7, 0x000001dd, 0x00050080, 0x00000003, 0x000001df, 0x000001d0, 0x00000017,
    0x00060041, 0x0000000b, 0x000001e0, 0x00000014, 0x00000017, 0x000001df, 0x0003003e, 0x000001e0,
    0x000001de, 0x0004003d, 0x00000003, 0x000001e1, 0x000000f5, 0x000500c2, 0x00000003, 0x000001e2,
    0x000001e1, 0x00000078, 0x000500c7, 0x00000003, 0x000001e3, 0x000001e2, 0x00000128, 0x000500c2,
    0x00000003, 0x000001e4, 0x000001e1, 0x00000060, 0x000500c7, 0x00000003, 0x000001e5, 0x000001e4,
    0x00000128, 0x000500c4, 0x00000003, 0x000001e6, 0x000001e5, 0x0000002a, 0x000500c5, 0x00000003,
    0x000001e7, 0x000001e3, 0x000001e6, 0x000500c2, 0x00000003, 0x000001e8, 0x000001e1, 0x0000002a,
    0x000500c7, 0x00000003, 0x000001e9, 0x000001e8, 0x00000128, 0x000500c4, 0x00000003, 0x000001ea,
    0x000001e9, 0x00000060, 0x000500c7, 0x00000003, 0x000001eb, 0x000001e1, 0x00000128, 0x000500c4,
    0x00000003, 0x000001ec, 0x000001eb, 0x00000078, 0x000500c5, 0x00000003, 0x000001ed, 0x000001ea,
    0x000001ec, 0x000500c5, 0x00000003, 0x000001ee, 0x000001e7, 0x000001ed, 0x00050080, 0x00000003,
    0x000001ef, 0x000001d0, 0x0000001c, 0x00060041, 0x0000000b, 0x000001f0, 0x00000014, 0x00000017,
    0x000001ef, 0x0003003e, 0x000001f0, 0x000001ee, 0x0004003d, 0x00000003, 0x000001f1, 0x000000f7,
    0x000500c2, 0x00000003, 0x000001f2, 0x000001f1, 0x00000078, 0x000500c7, 0x00000003, 0x000001f3,
    0x000001f2, 0x00000128, 0x000500c2, 0x00000003, 0x000001f4, 0x000001f1, 0x00000060, 0x000500c7,
    0x00000003, 0x000001f5, 0x000001f4, 0x00000128, 0x000500c4, 0x00000003, 0x000001f6, 0x000001f5,
    0x0000002a, 0x000500c5, 0x00000003, 0x000001f7, 0x000001f3, 0x000001f6, 0x000500c2, 0x00000003,
    0x000001f8, 0x000001f1, 0x0000002a, 0x000500c7, 0x00000003, 0x000001f9, 0x000001f8, 0x00000128,
    0x000500c4, 0x00000003, 0x000001fa, 0x000001f9, 0x00000060, 0x000500c7, 0x00000003, 0x000001fb,
    0x000001f1, 0x00000128, 0x000500c4, 0x00000003, 0x000001fc, 0x000001fb, 0x00000078, 0x000500c5,
    0x00000003, 0x000001fd, 0x000001fa, 0x000001fc, 0x000500c5, 0x00000003, 0x000001fe, 0x000001f7,
    0x000001fd, 0x00050080, 0x00000003, 0x000001ff, 0x000001d0, 0x00000038, 0x00060041, 0x0000000b,
    0x00000200, 0x00000014, 0x00000017, 0x000001ff, 0x0003003e, 0x00000200, 0x000001fe, 0x0004003d,
    0x00000003, 0x00000201, 0x000000f9, 0x000500c2, 0x00000003, 0x00000202, 0x00000201, 0x00000078,
    0x000500c7, 0x00000003, 0x00000203, 0x00000202, 0x00000128, 0x000500c2, 0x00000003, 0x00000204,
    0x00000201, 0x00000060, 0x000500c7, 0x00000003, 0x00000205, 0x00000204, 0x00000128, 0x000500c4,
    0x00000003, 0x00000206, 0x00000205, 0x0000002a, 0x000500c5, 0x00000003, 0x00000207, 0x00000203,
    0x00000206, 0x000500c2, 0x00000003, 0x00000208, 0x00000201, 0x0000002a, 0x000500c7, 0x00000003,
    0x00000209, 0x00000208, 0x00000128, 0x000500c4, 0x00000003, 0x0000020a, 0x00000209, 0x00000060,
    0x000500c7, 0x00000003, 0x0000020b, 0x00000201, 0x00000128, 0x000500c4, 0x00000003, 0x0000020c,
    0x0000020b, 0x00000078, 0x000500c5, 0x00000003, 0x0000020d, 0x0000020a, 0x0000020c, 0x000500c5,
    0x00000003, 0x0000020e, 0x00000207, 0x0000020d, 0x00050080, 0x00000003, 0x0000020f, 0x000001d0,
    0x0000003b, 0x00060041, 0x0000000b, 0x00000210, 0x00000014, 0x00000017, 0x0000020f, 0x0003003e,
    0x00000210, 0x0000020e, 0x0004003d, 0x00000003, 0x00000211, 0x000000fb, 0x000500c2, 0x00000003,
    0x00000212, 0x00000211, 0x00000078, 0x000500c7, 0x00000003, 0x00000213, 0x00000212, 0x00000128,
    0x000500c2, 0x00000003, 0x00000214, 0x00000211, 0x00000060, 0x000500c7, 0x00000003, 0x00000215,
    0x00000214, 0x00000128, 0x000500c4, 0x00000003, 0x00000216, 0x00000215, 0x0000002a, 0x000500c5,
    0x00000003, 0x00000217, 0x00000213, 0x00000216, 0x000500c2, 0x00000003, 0x00000218, 0x00000211,
    0x0000002a, 0x000500c7, 0x00000003, 0x00000219, 0x00000218, 0x00000128, 0x000500c4, 0x00000003,
    0x0000021a, 0x00000219, 0x00000060, 0x000500c7, 0x00000003, 0x0000021b, 0x00000211, 0x00000128,
    0x000500c4, 0x00000003, 0x0000021c, 0x0000021b, 0x00000078, 0x000500c5, 0x00000003, 0x0000021d,
    0x0000021a, 0x0000021c, 0x000500c5, 0x00000003, 0x0000021e, 0x00000217, 0x0000021d, 0x00050080,
    0x00000003, 0x0000021f, 0x000001d0, 0x0000003e, 0x00060041, 0x0000000b, 0x00000220, 0x00000014,
    0x00000017, 0x0000021f, 0x0003003e, 0x00000220, 0x0000021e, 0x0004003d, 0x00000003, 0x00000221,
    0x000000fd, 0x000500c2, 0x00000003, 0x00000222, 0x00000221, 0x00000078, 0x000500c7, 0x00000003,
    0x00000223, 0x00000222, 0x00000128, 0x000500c2, 0x00000003, 0x00000224, 0x00000221, 0x00000060,
    0x000500c7, 0x00000003, 0x00000225, 0x00000224, 0x00000128, 0x000500c4, 0x00000003, 0x00000226,
    0x00000225, 0x0000002a, 0x000500c5, 0x00000003, 0x00000227, 0x00000223, 0x00000226, 0x000500c2,
    0x00000003, 0x00000228, 0x00000221, 0x0000002a, 0x000500c7, 0x00000003, 0x00000229, 0x00000228,
    0x00000128, 0x000500c4, 0x00000003, 0x0000022a, 0x00000229, 0x00000060, 0x000500c7, 0x00000003,
    0x0000022b, 0x00000221, 0x00000128, 0x000500c4, 0x00000003, 0x0000022c, 0x0000022b, 0x00000078,
    0x000500c5, 0x00000003, 0x0000022d, 0x0000022a, 0x0000022c, 0x000500c5, 0x00000003, 0x0000022e,
    0x00000227, 0x0000022d, 0x00050080, 0x00000003, 0x0000022f, 0x000001d0, 0x00000041, 0x00060041,
    0x0000000b, 0x00000230, 0x00000014, 0x00000017, 0x0000022f, 0x0003003e, 0x00000230, 0x0000022e,
    0x0004003d, 0x00000003, 0x00000231, 0x000000ff, 0x000500c2, 0x00000003, 0x00000232, 0x00000231,
    0x00000078, 0x000500c7, 0x00000003, 0x00000233, 0x00000232, 0x00000128, 0x000500c2, 0x00000003,
    0x00000234, 0x00000231, 0x00000060, 0x000500c7, 0x00000003, 0x00000235, 0x00000234, 0x00000128,
    0x000500c4, 0x00000003, 0x00000236, 0x00000235, 0x0000002a, 0x000500c5, 0x00000003, 0x00000237,
    0x00000233, 0x00000236, 0x000500c2, 0x00000003, 0x00000238, 0x00000231, 0x0000002a, 0x000500c7,
    0x00000003, 0x00000239, 0x00000238, 0x00000128, 0x000500c4, 0x00000003, 0x0000023a, 0x00000239,
    0x00000060, 0x000500c7, 0x00000003, 0x0000023b, 0x00000231, 0x00000128, 0x000500c4, 0x00000003,
    0x0000023c, 0x0000023b, 0x00000078, 0x000500c5, 0x00000003, 0x0000023d, 0x0000023a, 0x0000023c,
    0x000500c5, 0x00000003, 0x0000023e, 0x00000237, 0x0000023d, 0x00050080, 0x00000003, 0x0000023f,
    0x000001d0, 0x0000002e, 0x00060041, 0x0000000b, 0x00000240, 0x00000014, 0x00000017, 0x0000023f,
    0x0003003e, 0x00000240, 0x0000023e, 0x0004003d, 0x00000003, 0x00000241, 0x00000101, 0x000500c2,
    0x00000003, 0x00000242, 0x00000241, 0x00000078, 0x000500c7, 0x00000003, 0x00000243, 0x00000242,
    0x00000128, 0x000500c2, 0x00000003, 0x00000244, 0x00000241, 0x00000060, 0x000500c7, 0x00000003,
    0x00000245, 0x00000244, 0x00000128, 0x000500c4, 0x00000003, 0x00000246, 0x00000245, 0x0000002a,
    0x000500c5, 0x00000003, 0x00000247, 0x00000243, 0x00000246, 0x000500c2, 0x00000003, 0x00000248,
    0x00000241, 0x0000002a, 0x000500c7, 0x00000003, 0x00000249, 0x00000248, 0x00000128, 0x000500c4,
    0x00000003, 0x0000024a, 0x00000249, 0x00000060, 0x000500c7, 0x00000003, 0x0000024b, 0x00000241,
    0x00000128, 0x000500c4, 0x00000003, 0x0000024c, 0x0000024b, 0x00000078, 0x000500c5, 0x00000003,
    0x0000024d, 0x0000024a, 0x0000024c, 0x000500c5, 0x00000003, 0x0000024e, 0x00000247, 0x0000024d,
    0x00050080, 0x00000003, 0x0000024f, 0x000001d0, 0x00000046, 0x00060041, 0x0000000b, 0x00000250,
    0x00000014, 0x00000017, 0x0000024f, 0x0003003e, 0x00000250, 0x0000024e, 0x000100fd, 0x00010038,
];

pub const SPIRV_AARCH64_ENCODE: &[u32] = &[
    0x07230203, 0x00010000, 0x00000000, 0x000001c3, 0x00000000, 0x00020011, 0x00000001, 0x0003000e,
    0x00000000, 0x00000001, 0x0006000f, 0x00000005, 0x00000015, 0x6e69616d, 0x00000000, 0x00000009,
    0x00060010, 0x00000015, 0x00000011, 0x00000040, 0x00000001, 0x00000001, 0x00040047, 0x00000009,
    0x0000000b, 0x0000001c, 0x00040047, 0x0000000a, 0x00000006, 0x00000004, 0x00030047, 0x0000000c,
    0x00000003, 0x00050048, 0x0000000c, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x0000000e,
    0x00000022, 0x00000000, 0x00040047, 0x0000000e, 0x00000021, 0x00000000, 0x00030047, 0x0000000f,
    0x00000003, 0x00050048, 0x0000000f, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000011,
    0x00000022, 0x00000000, 0x00040047, 0x00000011, 0x00000021, 0x00000001, 0x00030047, 0x00000012,
    0x00000003, 0x00050048, 0x00000012, 0x00000000, 0x00000023, 0x00000000, 0x00040047, 0x00000014,
    0x00000022, 0x00000000, 0x00040047, 0x00000014, 0x00000021, 0x00000002, 0x00020013, 0x00000001,
    0x00020014, 0x00000002, 0x00040015, 0x00000003, 0x00000020, 0x00000000, 0x00030021, 0x00000004,
    0x00000001, 0x00040020, 0x00000005, 0x00000007, 0x00000003, 0x00040017, 0x00000006, 0x00000003,
    0x00000003, 0x00040020, 0x00000007, 0x00000001, 0x00000006, 0x00040020, 0x00000008, 0x00000001,
    0x00000003, 0x0003001d, 0x0000000a, 0x00000003, 0x00040020, 0x0000000b, 0x00000002, 0x00000003,
    0x0003001e, 0x0000000c, 0x0000000a, 0x00040020, 0x0000000d, 0x00000002, 0x0000000c, 0x0003001e,
    0x0000000f, 0x0000000a, 0x00040020, 0x00000010, 0x00000002, 0x0000000f, 0x0003001e, 0x00000012,
    0x0000000a, 0x00040020, 0x00000013, 0x00000002, 0x00000012, 0x0004002b, 0x00000003, 0x00000017,
    0x00000000, 0x0004002b, 0x00000003, 0x0000001f, 0x00000004, 0x0004002b, 0x00000003, 0x00000023,
    0x00000001, 0x0004002b, 0x00000003, 0x00000027, 0x00000002, 0x0004002b, 0x00000003, 0x0000002b,
    0x00000003, 0x0004002b, 0x00000003, 0x0000002f, 0x0000001f, 0x0004002b, 0x00000003, 0x00000031,
    0x00000008, 0x0004002b, 0x00000003, 0x00000034, 0x00000010, 0x0004002b, 0x00000003, 0x00000037,
    0x00000018, 0x0004002b, 0x00000003, 0x00000039, 0x0000000f, 0x0004002b, 0x00000003, 0x0000003b,
    0x00000005, 0x0004002b, 0x00000003, 0x00000041, 0x00000015, 0x0004002b, 0x00000003, 0x00000043,
    0x0000ffff, 0x0004002b, 0x00000003, 0x00000046, 0x00000fff, 0x0004002b, 0x00000003, 0x00000048,
    0x0000000a, 0x0004002b, 0x00000003, 0x0000004c, 0xa9807bfd, 0x0004002b, 0x00000003, 0x0000004d,
    0x0000007f, 0x0004002b, 0x00000003, 0x00000051, 0xa8c07bfd, 0x0004002b, 0x00000003, 0x00000055,
    0xd503201f, 0x0004002b, 0x00000003, 0x00000056, 0x910003fd, 0x0004002b, 0x00000003, 0x00000057,
    0xd10003ff, 0x0004002b, 0x00000003, 0x00000059, 0x910003ff, 0x0004002b, 0x00000003, 0x0000005b,
    0xd65f03c0, 0x0004002b, 0x00000003, 0x0000005c, 0xd2800000, 0x0004002b, 0x00000003, 0x00000060,
    0xf2800000, 0x0004002b, 0x00000003, 0x00000064, 0x92800000, 0x0004002b, 0x00000003, 0x00000068,
    0x8b000000, 0x0004002b, 0x00000003, 0x0000006a, 0xcb000000, 0x0004002b, 0x00000003, 0x0000006c,
    0x9b007c00, 0x0004002b, 0x00000003, 0x0000006e, 0x9ac00c00, 0x0004002b, 0x00000003, 0x00000070,
    0x9b008000, 0x0004002b, 0x00000003, 0x00000075, 0x8a000000, 0x0004002b, 0x00000003, 0x00000077,
    0xaa000000, 0x0004002b, 0x00000003, 0x00000079, 0xca000000, 0x0004002b, 0x00000003, 0x0000007b,
    0x9ac02000, 0x0004002b, 0x00000003, 0x0000007d, 0x9ac02800, 0x0004002b, 0x00000003, 0x0000007f,
    0xeb00001f, 0x0004002b, 0x00000003, 0x00000082, 0x9a9f07e0, 0x0004002b, 0x00000003, 0x00000084,
    0x0000000c, 0x0004002b, 0x00000003, 0x00000088, 0xf80003a0, 0x0004002b, 0x00000003, 0x00000089,
    0x000001ff, 0x0004002b, 0x00000003, 0x0000008e, 0xf84003a0, 0x0004002b, 0x00000003, 0x00000093,
    0x14000000, 0x0004002b, 0x00000003, 0x00000094, 0x03ffffff, 0x0004002b, 0x00000003, 0x00000097,
    0xb4000000, 0x0004002b, 0x00000003, 0x00000098, 0x0007ffff, 0x0004002b, 0x00000003, 0x0000009d,
    0xb5000000, 0x0004002b, 0x00000003, 0x000000a2, 0x94000000, 0x0004002b, 0x00000003, 0x000000a5,
    0x90000000, 0x0004002b, 0x00000003, 0x000000a7, 0x91000000, 0x0004002b, 0x00000003, 0x000000aa,
    0xf9400000, 0x0004002b, 0x00000003, 0x000000af, 0xf90003e0, 0x0004002b, 0x00000003, 0x000000b5,
    0xf94003e0, 0x0004002b, 0x00000003, 0x000000bc, 0xf9000000, 0x0004002b, 0x00000003, 0x000000be,
    0x39800000, 0x0004002b, 0x00000003, 0x000000c0, 0x39000000, 0x0004002b, 0x00000003, 0x000000c2,
    0x93407c00, 0x0004002b, 0x00000003, 0x000000c4, 0x9ac00800, 0x0004002b, 0x00000003, 0x000000c6,
    0x9ac02400, 0x0004002b, 0x00000003, 0x000000c8, 0x2a0003e0, 0x0004002b, 0x00000003, 0x000000cc,
    0x39400000, 0x0004002b, 0x00000003, 0x000000ce, 0x79800000, 0x0004002b, 0x00000003, 0x000000d0,
    0x79400000, 0x0004002b, 0x00000003, 0x000000d2, 0x79000000, 0x0004002b, 0x00000003, 0x000000d4,
    0xb9800000, 0x0004002b, 0x00000003, 0x000000d6, 0xb9400000, 0x0004002b, 0x00000003, 0x000000d8,
    0xb9000000, 0x0004002b, 0x00000003, 0x000000dc, 0x910003e0, 0x0004002b, 0x00000003, 0x000000df,
    0xd63f0000, 0x0004002b, 0x00000003, 0x000000e1, 0x9e670000, 0x0004002b, 0x00000003, 0x000000e3,
    0x9e660000, 0x0004002b, 0x00000003, 0x000000e5, 0x1e270000, 0x0004002b, 0x00000003, 0x000000e7,
    0x1e260000, 0x0004002b, 0x00000003, 0x000000e9, 0x1e22c000, 0x0004002b, 0x00000003, 0x000000eb,
    0x1e624000, 0x0004002b, 0x00000003, 0x000000ed, 0x9e620000, 0x0004002b, 0x00000003, 0x000000ef,
    0x9e630000, 0x0004002b, 0x00000003, 0x000000f1, 0x9e780000, 0x0004002b, 0x00000003, 0x000000f3,
    0x1e602800, 0x0004002b, 0x00000003, 0x000000f5, 0x1e603800, 0x0004002b, 0x00000003, 0x000000f7,
    0x1e600800, 0x0004002b, 0x00000003, 0x000000f9, 0x1e601800, 0x0004002b, 0x00000003, 0x000000fb,
    0x1e602000, 0x0004002b, 0x00000003, 0x000000fe, 0x1e614000, 0x0004002b, 0x00000003, 0x00000100,
    0xaa0003e0, 0x0004002b, 0x00000003, 0x00000104, 0x00000043, 0x0004002b, 0x00000003, 0x00000107,
    0x00000042, 0x0004002b, 0x00000003, 0x0000010a, 0x00000041, 0x0004002b, 0x00000003, 0x0000010d,
    0x00000040, 0x0004002b, 0x00000003, 0x00000110, 0x0000003f, 0x0004002b, 0x00000003, 0x00000113,
    0x0000003e, 0x0004002b, 0x00000003, 0x00000116, 0x0000003d, 0x0004002b, 0x00000003, 0x00000119,
    0x0000003c, 0x0004002b, 0x00000003, 0x0000011c, 0x0000003b, 0x0004002b, 0x00000003, 0x0000011f,
    0x0000003a, 0x0004002b, 0x00000003, 0x00000122, 0x00000039, 0x0004002b, 0x00000003, 0x00000125,
    0x00000038, 0x0004002b, 0x00000003, 0x00000128, 0x00000037, 0x0004002b, 0x00000003, 0x0000012b,
    0x00000036, 0x0004002b, 0x00000003, 0x0000012e, 0x00000035, 0x0004002b, 0x00000003, 0x00000131,
    0x00000034, 0x0004002b, 0x00000003, 0x00000134, 0x00000033, 0x0004002b, 0x00000003, 0x00000137,
    0x00000032, 0x0004002b, 0x00000003, 0x0000013a, 0x00000031, 0x0004002b, 0x00000003, 0x0000013d,
    0x00000030, 0x0004002b, 0x00000003, 0x00000140, 0x0000002f, 0x0004002b, 0x00000003, 0x00000143,
    0x0000002e, 0x0004002b, 0x00000003, 0x00000146, 0x0000002d, 0x0004002b, 0x00000003, 0x00000149,
    0x0000002c, 0x0004002b, 0x00000003, 0x0000014c, 0x0000002b, 0x0004002b, 0x00000003, 0x0000014f,
    0x0000002a, 0x0004002b, 0x00000003, 0x00000152, 0x00000029, 0x0004002b, 0x00000003, 0x00000155,
    0x00000028, 0x0004002b, 0x00000003, 0x00000158, 0x00000027, 0x0004002b, 0x00000003, 0x0000015b,
    0x00000026, 0x0004002b, 0x00000003, 0x0000015e, 0x00000025, 0x0004002b, 0x00000003, 0x00000161,
    0x00000024, 0x0004002b, 0x00000003, 0x00000164, 0x00000023, 0x0004002b, 0x00000003, 0x00000167,
    0x00000022, 0x0004002b, 0x00000003, 0x0000016a, 0x00000021, 0x0004002b, 0x00000003, 0x0000016d,
    0x00000020, 0x0004002b, 0x00000003, 0x00000172, 0x0000001e, 0x0004002b, 0x00000003, 0x00000175,
    0x0000001d, 0x0004002b, 0x00000003, 0x00000178, 0x0000001c, 0x0004002b, 0x00000003, 0x0000017b,
    0x0000001b, 0x0004002b, 0x00000003, 0x0000017e, 0x0000001a, 0x0004002b, 0x00000003, 0x00000181,
    0x00000019, 0x0004002b, 0x00000003, 0x00000186, 0x00000017, 0x0004002b, 0x00000003, 0x00000189,
    0x00000016, 0x0004002b, 0x00000003, 0x0000018e, 0x00000014, 0x0004002b, 0x00000003, 0x00000191,
    0x00000013, 0x0004002b, 0x00000003, 0x00000194, 0x00000012, 0x0004002b, 0x00000003, 0x00000197,
    0x00000011, 0x0004002b, 0x00000003, 0x0000019e, 0x0000000e, 0x0004002b, 0x00000003, 0x000001a1,
    0x0000000d, 0x0004002b, 0x00000003, 0x000001a6, 0x0000000b, 0x0004002b, 0x00000003, 0x000001ab,
    0x00000009, 0x0004002b, 0x00000003, 0x000001b0, 0x00000007, 0x0004002b, 0x00000003, 0x000001b3,
    0x00000006, 0x0004003b, 0x00000007, 0x00000009, 0x00000001, 0x0004003b, 0x0000000d, 0x0000000e,
    0x00000002, 0x0004003b, 0x00000010, 0x00000011, 0x00000002, 0x0004003b, 0x00000013, 0x00000014,
    0x00000002, 0x00050036, 0x00000001, 0x00000015, 0x00000000, 0x00000004, 0x000200f8, 0x00000016,
    0x00050041, 0x00000008, 0x00000018, 0x00000009, 0x00000017, 0x0004003d, 0x00000003, 0x00000019,
    0x00000018, 0x00060041, 0x0000000b, 0x0000001a, 0x0000000e, 0x00000017, 0x00000017, 0x0004003d,
    0x00000003, 0x0000001b, 0x0000001a, 0x000500ae, 0x00000002, 0x0000001c, 0x00000019, 0x0000001b,
    0x000300f7, 0x0000001e, 0x00000000, 0x000400fa, 0x0000001c, 0x0000001d, 0x0000001e, 0x000200f8,
    0x0000001d, 0x000100fd, 0x000200f8, 0x0000001e, 0x00050084, 0x00000003, 0x00000020, 0x00000019,
    0x0000001f, 0x00060041, 0x0000000b, 0x00000021, 0x00000011, 0x00000017, 0x00000020, 0x0004003d,
    0x00000003, 0x00000022, 0x00000021, 0x00050080, 0x00000003, 0x00000024, 0x00000020, 0x00000023,
    0x00060041, 0x0000000b, 0x00000025, 0x00000011, 0x00000017, 0x00000024, 0x0004003d, 0x00000003,
    0x00000026, 0x00000025, 0x00050080, 0x00000003, 0x00000028, 0x00000020, 0x00000027, 0x00060041,
    0x0000000b, 0x00000029, 0x00000011, 0x00000017, 0x00000028, 0x0004003d, 0x00000003, 0x0000002a,
    0x00000029, 0x00050080, 0x00000003, 0x0000002c, 0x00000020, 0x0000002b, 0x00060041, 0x0000000b,
    0x0000002d, 0x00000011, 0x00000017, 0x0000002c, 0x0004003d, 0x00000003, 0x0000002e, 0x0000002d,
    0x000500c7, 0x00000003, 0x00000030, 0x00000026, 0x0000002f, 0x000500c2, 0x00000003, 0x00000032,
    0x00000026, 0x00000031, 0x000500c7, 0x00000003, 0x00000033, 0x00000032, 0x0000002f, 0x000500c2,
    0x00000003, 0x00000035, 0x00000026, 0x00000034, 0x000500c7, 0x00000003, 0x00000036, 0x00000035,
    0x0000002f, 0x000500c2, 0x00000003, 0x00000038, 0x00000026, 0x00000037, 0x000500c7, 0x00000003,
    0x0000003a, 0x00000038, 0x00000039, 0x000500c4, 0x00000003, 0x0000003c, 0x00000033, 0x0000003b,
    0x000500c4, 0x00000003, 0x0000003d, 0x00000036, 0x00000034, 0x000500c5, 0x00000003, 0x0000003e,
    0x0000003c, 0x00000030, 0x000500c5, 0x00000003, 0x0000003f, 0x0000003d, 0x0000003e, 0x000500c7,
    0x00000003, 0x00000040, 0x0000002e, 0x0000002b, 0x000500c4, 0x00000003, 0x00000042, 0x00000040,
    0x00000041, 0x000500c7, 0x00000003, 0x00000044, 0x0000002a, 0x00000043, 0x000500c4, 0x00000003,
    0x00000045, 0x00000044, 0x0000003b, 0x000500c7, 0x00000003, 0x00000047, 0x0000002a, 0x00000046,
    0x000500c4, 0x00000003, 0x00000049, 0x00000047, 0x00000048, 0x00050087, 0x00000003, 0x0000004a,
    0x0000002a, 0x00000031, 0x00050082, 0x00000003, 0x0000004b, 0x00000017, 0x0000004a, 0x000500c7,
    0x00000003, 0x0000004e, 0x0000004b, 0x0000004d, 0x000500c4, 0x00000003, 0x0000004f, 0x0000004e,
    0x00000039, 0x000500c5, 0x00000003, 0x00000050, 0x0000004c, 0x0000004f, 0x000500c7, 0x00000003,
    0x00000052, 0x0000004a, 0x0000004d, 0x000500c4, 0x00000003, 0x00000053, 0x00000052, 0x00000039,
    0x000500c5, 0x00000003, 0x00000054, 0x00000051, 0x00000053, 0x000500c5, 0x00000003, 0x00000058,
    0x00000057, 0x00000049, 0x000500c5, 0x00000003, 0x0000005a, 0x00000059, 0x00000049, 0x000500c5,
    0x00000003, 0x0000005d, 0x0000005c, 0x00000042, 0x000500c5, 0x00000003, 0x0000005e, 0x00000045,
    0x00000030, 0x000500c5, 0x00000003, 0x0000005f, 0x0000005d, 0x0000005e, 0x000500c5, 0x00000003,
    0x00000061, 0x00000060, 0x00000042, 0x000500c5, 0x00000003, 0x00000062, 0x00000045, 0x00000030,
    0x000500c5, 0x00000003, 0x00000063, 0x00000061, 0x00000062, 0x000500c5, 0x00000003, 0x00000065,
    0x00000064, 0x00000042, 0x000500c5, 0x00000003, 0x00000066, 0x00000045, 0x00000030, 0x000500c5,
    0x00000003, 0x00000067, 0x00000065, 0x00000066, 0x000500c5, 0x00000003, 0x00000069, 0x00000068,
    0x0000003f, 0x000500c5, 0x00000003, 0x0000006b, 0x0000006a, 0x0000003f, 0x000500c5, 0x00000003,
    0x0000006d, 0x0000006c, 0x0000003f, 0x000500c5, 0x00000003, 0x0000006f, 0x0000006e, 0x0000003f,
    0x000500c7, 0x00000003, 0x00000071, 0x0000002e, 0x0000002f, 0x000500c4, 0x00000003, 0x00000072,
    0x00000071, 0x00000048, 0x000500c5, 0x00000003, 0x00000073, 0x00000070, 0x00000072, 0x000500c5,
    0x00000003, 0x00000074, 0x00000073, 0x0000003f, 0x000500c5, 0x00000003, 0x00000076, 0x00000075,
    0x0000003f, 0x000500c5, 0x00000003, 0x00000078, 0x00000077, 0x0000003f, 0x000500c5, 0x00000003,
    0x0000007a, 0x00000079, 0x0000003f, 0x000500c5, 0x00000003, 0x0000007c, 0x0000007b, 0x0000003f,
    0x000500c5, 0x00000003, 0x0000007e, 0x0000007d, 0x0000003f, 0x000500c5, 0x00000003, 0x00000080,
    0x0000003d, 0x0000003c, 0x000500c5, 0x00000003, 0x00000081, 0x0000007f, 0x00000080, 0x000500c6,
    0x00000003, 0x00000083, 0x0000003a, 0x00000023, 0x000500c4, 0x00000003, 0x00000085, 0x00000083,
    0x00000084, 0x000500c5, 0x00000003, 0x00000086, 0x00000085, 0x00000030, 0x000500c5, 0x00000003,
    0x00000087, 0x00000082, 0x00000086, 0x000500c7, 0x00000003, 0x0000008a, 0x0000002a, 0x00000089,
    0x000500c4, 0x00000003, 0x0000008b, 0x0000008a, 0x00000084, 0x000500c5, 0x00000003, 0x0000008c,
    0x0000008b, 0x00000030, 0x000500c5, 0x00000003, 0x0000008d, 0x00000088, 0x0000008c, 0x000500c7,
    0x00000003, 0x0000008f, 0x0000002a, 0x00000089, 0x000500c4, 0x00000003, 0x00000090, 0x0000008f,
    0x00000084, 0x000500c5, 0x00000003, 0x00000091, 0x00000090, 0x00000030, 0x000500c5, 0x00000003,
    0x00000092, 0x0000008e, 0x00000091, 0x000500c7, 0x00000003, 0x00000095, 0x0000002a, 0x00000094,
    0x000500c5, 0x00000003, 0x00000096, 0x00000093, 0x00000095, 0x000500c7, 0x00000003, 0x00000099,
    0x0000002a, 0x00000098, 0x000500c4, 0x00000003, 0x0000009a, 0x00000099, 0x0000003b, 0x000500c5,
    0x00000003, 0x0000009b, 0x0000009a, 0x00000030, 0x000500c5, 0x00000003, 0x0000009c, 0x00000097,
    0x0000009b, 0x000500c7, 0x00000003, 0x0000009e, 0x0000002a, 0x00000098, 0x000500c4, 0x00000003,
    0x0000009f, 0x0000009e, 0x0000003b, 0x000500c5, 0x00000003, 0x000000a0, 0x0000009f, 0x00000030,
    0x000500c5, 0x00000003, 0x000000a1, 0x0000009d, 0x000000a0, 0x000500c7, 0x00000003, 0x000000a3,
    0x0000002a, 0x00000094, 0x000500c5, 0x00000003, 0x000000a4, 0x000000a2, 0x000000a3, 0x000500c5,
    0x00000003, 0x000000a6, 0x000000a5, 0x00000030, 0x000500c5, 0x00000003, 0x000000a8, 0x00000049,
    0x0000003e, 0x000500c5, 0x00000003, 0x000000a9, 0x000000a7, 0x000000a8, 0x000500c5, 0x00000003,
    0x000000ab, 0x00000049, 0x0000003e, 0x000500c5, 0x00000003, 0x000000ac, 0x000000aa, 0x000000ab,
    0x000500c5, 0x00000003, 0x000000ad, 0x00000049, 0x0000003e, 0x000500c5, 0x00000003, 0x000000ae,
    0x000000a7, 0x000000ad, 0x000500c2, 0x00000003, 0x000000b0, 0x0000002a, 0x0000002b, 0x000500c7,
    0x00000003, 0x000000b1, 0x000000b0, 0x00000046, 0x000500c4, 0x00000003, 0x000000b2, 0x000000b1,
    0x00000048, 0x000500c5, 0x00000003, 0x000000b3, 0x000000b2, 0x00000030, 0x000500c5, 0x00000003,
    0x000000b4, 0x000000af, 0x000000b3, 0x000500c2, 0x00000003, 0x000000b6, 0x0000002a, 0x0000002b,
    0x000500c7, 0x00000003, 0x000000b7, 0x000000b6, 0x00000046, 0x000500c4, 0x00000003, 0x000000b8,
    0x000000b7, 0x00000048, 0x000500c5, 0x00000003, 0x000000b9, 0x000000b8, 0x00000030, 0x000500c5,
    0x00000003, 0x000000ba, 0x000000b5, 0x000000b9, 0x000500c5, 0x00000003, 0x000000bb, 0x000000aa,
    0x0000003e, 0x000500c5, 0x00000003, 0x000000bd, 0x000000bc, 0x0000003e, 0x000500c5, 0x00000003,
    0x000000bf, 0x000000be, 0x0000003e, 0x000500c5, 0x00000003, 0x000000c1, 0x000000c0, 0x0000003e,
    0x000500c5, 0x00000003, 0x000000c3, 0x000000c2, 0x0000003e, 0x000500c5, 0x00000003, 0x000000c5,
    0x000000c4, 0x0000003f, 0x000500c5, 0x00000003, 0x000000c7, 0x000000c6, 0x0000003f, 0x000500c4,
    0x00000003, 0x000000c9, 0x00000033, 0x00000034, 0x000500c5, 0x00000003, 0x000000ca, 0x000000c9,
    0x00000030, 0x000500c5, 0x00000003, 0x000000cb, 0x000000c8, 0x000000ca, 0x000500c5, 0x00000003,
    0x000000cd, 0x000000cc, 0x0000003e, 0x000500c5, 0x00000003, 0x000000cf, 0x000000ce, 0x0000003e,
    0x000500c5, 0x00000003, 0x000000d1, 0x000000d0, 0x0000003e, 0x000500c5, 0x00000003, 0x000000d3,
    0x000000d2, 0x0000003e, 0x000500c5, 0x00000003, 0x000000d5, 0x000000d4, 0x0000003e, 0x000500c5,
    0x00000003, 0x000000d7, 0x000000d6, 0x0000003e, 0x000500c5, 0x00000003, 0x000000d9, 0x000000d8,
    0x0000003e, 0x000500c5, 0x00000003, 0x000000da, 0x00000049, 0x0000003e, 0x000500c5, 0x00000003,
    0x000000db, 0x000000d4, 0x000000da, 0x000500c5, 0x00000003, 0x000000dd, 0x00000049, 0x00000030,
    0x000500c5, 0x00000003, 0x000000de, 0x000000dc, 0x000000dd, 0x000500c5, 0x00000003, 0x000000e0,
    0x000000df, 0x0000003c, 0x000500c5, 0x00000003, 0x000000e2, 0x000000e1, 0x0000003e, 0x000500c5,
    0x00000003, 0x000000e4, 0x000000e3, 0x0000003e, 0x000500c5, 0x00000003, 0x000000e6, 0x000000e5,
    0x0000003e, 0x000500c5, 0x00000003, 0x000000e8, 0x000000e7, 0x0000003e, 0x000500c5, 0x00000003,
    0x000000ea, 0x000000e9, 0x0000003e, 0x000500c5, 0x00000003, 0x000000ec, 0x000000eb, 0x0000003e,
    0x000500c5, 0x00000003, 0x000000ee, 0x000000ed, 0x0000003e, 0x000500c5, 0x00000003, 0x000000f0,
    0x000000ef, 0x0000003e, 0x000500c5, 0x00000003, 0x000000f2, 0x000000f1, 0x0000003e, 0x000500c5,
    0x00000003, 0x000000f4, 0x000000f3, 0x0000003f, 0x000500c5, 0x00000003, 0x000000f6, 0x000000f5,
    0x0000003f, 0x000500c5, 0x00000003, 0x000000f8, 0x000000f7, 0x0000003f, 0x000500c5, 0x00000003,
    0x000000fa, 0x000000f9, 0x0000003f, 0x000500c5, 0x00000003, 0x000000fc, 0x0000003d, 0x0000003c,
    0x000500c5, 0x00000003, 0x000000fd, 0x000000fb, 0x000000fc, 0x000500c5, 0x00000003, 0x000000ff,
    0x000000fe, 0x0000003e, 0x000500c4, 0x00000003, 0x00000101, 0x00000033, 0x00000034, 0x000500c5,
    0x00000003, 0x00000102, 0x00000101, 0x00000030, 0x000500c5, 0x00000003, 0x00000103, 0x00000100,
    0x00000102, 0x000500aa, 0x00000002, 0x00000105, 0x00000022, 0x00000104, 0x000600a9, 0x00000003,
    0x00000106, 0x00000105, 0x00000103, 0x00000055, 0x000500aa, 0x00000002, 0x00000108, 0x00000022,
    0x00000107, 0x000600a9, 0x00000003, 0x00000109, 0x00000108, 0x000000ff, 0x00000106, 0x000500aa,
    0x00000002, 0x0000010b, 0x00000022, 0x0000010a, 0x000600a9, 0x00000003, 0x0000010c, 0x0000010b,
    0x000000fd, 0x00000109, 0x000500aa, 0x00000002, 0x0000010e, 0x00000022, 0x0000010d, 0x000600a9,
    0x00000003, 0x0000010f, 0x0000010e, 0x000000fa, 0x0000010c, 0x000500aa, 0x00000002, 0x00000111,
    0x00000022, 0x00000110, 0x000600a9, 0x00000003, 0x00000112, 0x00000111, 0x000000f8, 0x0000010f,
    0x000500aa, 0x00000002, 0x00000114, 0x00000022, 0x00000113, 0x000600a9, 0x00000003, 0x00000115,
    0x00000114, 0x000000f6, 0x00000112, 0x000500aa, 0x00000002, 0x00000117, 0x00000022, 0x00000116,
    0x000600a9, 0x00000003, 0x00000118, 0x00000117, 0x000000f4, 0x00000115, 0x000500aa, 0x00000002,
    0x0000011a, 0x00000022, 0x00000119, 0x000600a9, 0x00000003, 0x0000011b, 0x0000011a, 0x000000f2,
    0x00000118, 0x000500aa, 0x00000002, 0x0000011d, 0x00000022, 0x0000011c, 0x000600a9, 0x00000003,
    0x0000011e, 0x0000011d, 0x000000f0, 0x0000011b, 0x000500aa, 0x00000002, 0x00000120, 0x00000022,
    0x0000011f, 0x000600a9, 0x00000003, 0x00000121, 0x00000120, 0x000000ee, 0x0000011e, 0x000500aa,
    0x00000002, 0x00000123, 0x00000022, 0x00000122, 0x000600a9, 0x00000003, 0x00000124, 0x00000123,
    0x000000ec, 0x00000121, 0x000500aa, 0x00000002, 0x00000126, 0x00000022, 0x00000125, 0x000600a9,
    0x00000003, 0x00000127, 0x00000126, 0x000000ea, 0x00000124, 0x000500aa, 0x00000002, 0x00000129,
    0x00000022, 0x00000128, 0x000600a9, 0x00000003, 0x0000012a, 0x00000129, 0x000000e8, 0x00000127,
    0x000500aa, 0x00000002, 0x0000012c, 0x00000022, 0x0000012b, 0x000600a9, 0x00000003, 0x0000012d,
    0x0000012c, 0x000000e6, 0x0000012a, 0x000500aa, 0x00000002, 0x0000012f, 0x00000022, 0x0000012e,
    0x000600a9, 0x00000003, 0x00000130, 0x0000012f, 0x000000e4, 0x0000012d, 0x000500aa, 0x00000002,
    0x00000132, 0x00000022, 0x00000131, 0x000600a9, 0x00000003, 0x00000133, 0x00000132, 0x000000e2,
    0x00000130, 0x000500aa, 0x00000002, 0x00000135, 0x00000022, 0x00000134, 0x000600a9, 0x00000003,
    0x00000136, 0x00000135, 0x000000e0, 0x00000133, 0x000500aa, 0x00000002, 0x00000138, 0x00000022,
    0x00000137, 0x000600a9, 0x00000003, 0x00000139, 0x00000138, 0x000000de, 0x00000136, 0x000500aa,
    0x00000002, 0x0000013b, 0x00000022, 0x0000013a, 0x000600a9, 0x00000003, 0x0000013c, 0x0000013b,
    0x000000db, 0x00000139, 0x000500aa, 0x00000002, 0x0000013e, 0x00000022, 0x0000013d, 0x000600a9,
    0x00000003, 0x0000013f, 0x0000013e, 0x000000d9, 0x0000013c, 0x000500aa, 0x00000002, 0x00000141,
    0x00000022, 0x00000140, 0x000600a9, 0x00000003, 0x00000142, 0x00000141, 0x000000d7, 0x0000013f,
    0x000500aa, 0x00000002, 0x00000144, 0x00000022, 0x00000143, 0x000600a9, 0x00000003, 0x00000145,
    0x00000144, 0x000000d5, 0x00000142, 0x000500aa, 0x00000002, 0x00000147, 0x00000022, 0x00000146,
    0x000600a9, 0x00000003, 0x00000148, 0x00000147, 0x000000d3, 0x00000145, 0x000500aa, 0x00000002,
    0x0000014a, 0x00000022, 0x00000149, 0x000600a9, 0x00000003, 0x0000014b, 0x0000014a, 0x000000d1,
    0x00000148, 0x000500aa, 0x00000002, 0x0000014d, 0x00000022, 0x0000014c, 0x000600a9, 0x00000003,
    0x0000014e, 0x0000014d, 0x000000cf, 0x0000014b, 0x000500aa, 0x00000002, 0x00000150, 0x00000022,
    0x0000014f, 0x000600a9, 0x00000003, 0x00000151, 0x00000150, 0x000000cd, 0x0000014e, 0x000500aa,
    0x00000002, 0x00000153, 0x00000022, 0x00000152, 0x000600a9, 0x00000003, 0x00000154, 0x00000153,
    0x000000cb, 0x00000151, 0x000500aa, 0x00000002, 0x00000156, 0x00000022, 0x00000155, 0x000600a9,
    0x00000003, 0x00000157, 0x00000156, 0x000000c7, 0x00000154, 0x000500aa, 0x00000002, 0x00000159,
    0x00000022, 0x00000158, 0x000600a9, 0x00000003, 0x0000015a, 0x00000159, 0x000000c5, 0x00000157,
    0x000500aa, 0x00000002, 0x0000015c, 0x00000022, 0x0000015b, 0x000600a9, 0x00000003, 0x0000015d,
    0x0000015c, 0x000000c3, 0x0000015a, 0x000500aa, 0x00000002, 0x0000015f, 0x00000022, 0x0000015e,
    0x000600a9, 0x00000003, 0x00000160, 0x0000015f, 0x000000c1, 0x0000015d, 0x000500aa, 0x00000002,
    0x00000162, 0x00000022, 0x00000161, 0x000600a9, 0x00000003, 0x00000163, 0x00000162, 0x000000bf,
    0x00000160, 0x000500aa, 0x00000002, 0x00000165, 0x00000022, 0x00000164, 0x000600a9, 0x00000003,
    0x00000166, 0x00000165, 0x000000bd, 0x00000163, 0x000500aa, 0x00000002, 0x00000168, 0x00000022,
    0x00000167, 0x000600a9, 0x00000003, 0x00000169, 0x00000168, 0x000000bb, 0x00000166, 0x000500aa,
    0x00000002, 0x0000016b, 0x00000022, 0x0000016a, 0x000600a9, 0x00000003, 0x0000016c, 0x0000016b,
    0x000000ba, 0x00000169, 0x000500aa, 0x00000002, 0x0000016e, 0x00000022, 0x0000016d, 0x000600a9,
    0x00000003, 0x0000016f, 0x0000016e, 0x000000b4, 0x0000016c, 0x000500aa, 0x00000002, 0x00000170,
    0x00000022, 0x0000002f, 0x000600a9, 0x00000003, 0x00000171, 0x00000170, 0x000000ae, 0x0000016f,
    0x000500aa, 0x00000002, 0x00000173, 0x00000022, 0x00000172, 0x000600a9, 0x00000003, 0x00000174,
    0x00000173, 0x000000ac, 0x00000171, 0x000500aa, 0x00000002, 0x00000176, 0x00000022, 0x00000175,
    0x000600a9, 0x00000003, 0x00000177, 0x00000176, 0x000000a9, 0x00000174, 0x000500aa, 0x00000002,
    0x00000179, 0x00000022, 0x00000178, 0x000600a9, 0x00000003, 0x0000017a, 0x00000179, 0x000000a6,
    0x00000177, 0x000500aa, 0x00000002, 0x0000017c, 0x00000022, 0x0000017b, 0x000600a9, 0x00000003,
    0x0000017d, 0x0000017c, 0x000000a4, 0x0000017a, 0x000500aa, 0x00000002, 0x0000017f, 0x00000022,
    0x0000017e, 0x000600a9, 0x00000003, 0x00000180, 0x0000017f, 0x000000a1, 0x0000017d, 0x000500aa,
    0x00000002, 0x00000182, 0x00000022, 0x00000181, 0x000600a9, 0x00000003, 0x00000183, 0x00000182,
    0x0000009c, 0x00000180, 0x000500aa, 0x00000002, 0x00000184, 0x00000022, 0x00000037, 0x000600a9,
    0x00000003, 0x00000185, 0x00000184, 0x00000096, 0x00000183, 0x000500aa, 0x00000002, 0x00000187,
    0x00000022, 0x00000186, 0x000600a9, 0x00000003, 0x00000188, 0x00000187, 0x00000092, 0x00000185,
    0x000500aa, 0x00000002, 0x0000018a, 0x00000022, 0x00000189, 0x000600a9, 0x00000003, 0x0000018b,
    0x0000018a, 0x0000008d, 0x00000188, 0x000500aa, 0x00000002, 0x0000018c, 0x00000022, 0x00000041,
    0x000600a9, 0x00000003, 0x0000018d, 0x0000018c, 0x00000087, 0x0000018b, 0x000500aa, 0x00000002,
    0x0000018f, 0x00000022, 0x0000018e, 0x000600a9, 0x00000003, 0x00000190, 0x0000018f, 0x00000081,
    0x0000018d, 0x000500aa, 0x00000002, 0x00000192, 0x00000022, 0x00000191, 0x000600a9, 0x00000003,
    0x00000193, 0x00000192, 0x0000007e, 0x00000190, 0x000500aa, 0x00000002, 0x00000195, 0x00000022,
    0x00000194, 0x000600a9, 0x00000003, 0x00000196, 0x00000195, 0x0000007c, 0x00000193, 0x000500aa,
    0x00000002, 0x00000198, 0x00000022, 0x00000197, 0x000600a9, 0x00000003, 0x00000199, 0x00000198,
    0x0000007a, 0x00000196, 0x000500aa, 0x00000002, 0x0000019a, 0x00000022, 0x00000034, 0x000600a9,
    0x00000003, 0x0000019b, 0x0000019a, 0x00000078, 0x00000199, 0x000500aa, 0x00000002, 0x0000019c,
    0x00000022, 0x00000039, 0x000600a9, 0x00000003, 0x0000019d, 0x0000019c, 0x00000076, 0x0000019b,
    0x000500aa, 0x00000002, 0x0000019f, 0x00000022, 0x0000019e, 0x000600a9, 0x00000003, 0x000001a0,
    0x0000019f, 0x00000074, 0x0000019d, 0x000500aa, 0x00000002, 0x000001a2, 0x00000022, 0x000001a1,
    0x000600a9, 0x00000003, 0x000001a3, 0x000001a2, 0x0000006f, 0x000001a0, 0x000500aa, 0x00000002,
    0x000001a4, 0x00000022, 0x00000084, 0x000600a9, 0x00000003, 0x000001a5, 0x000001a4, 0x0000006d,
    0x000001a3, 0x000500aa, 0x00000002, 0x000001a7, 0x00000022, 0x000001a6, 0x000600a9, 0x00000003,
    0x000001a8, 0x000001a7, 0x0000006b, 0x000001a5, 0x000500aa, 0x00000002, 0x000001a9, 0x00000022,
    0x00000048, 0x000600a9, 0x00000003, 0x000001aa, 0x000001a9, 0x00000069, 0x000001a8, 0x000500aa,
    0x00000002, 0x000001ac, 0x00000022, 0x000001ab, 0x000600a9, 0x00000003, 0x000001ad, 0x000001ac,
    0x00000067, 0x000001aa, 0x000500aa, 0x00000002, 0x000001ae, 0x00000022, 0x00000031, 0x000600a9,
    0x00000003, 0x000001af, 0x000001ae, 0x00000063, 0x000001ad, 0x000500aa, 0x00000002, 0x000001b1,
    0x00000022, 0x000001b0, 0x000600a9, 0x00000003, 0x000001b2, 0x000001b1, 0x0000005f, 0x000001af,
    0x000500aa, 0x00000002, 0x000001b4, 0x00000022, 0x000001b3, 0x000600a9, 0x00000003, 0x000001b5,
    0x000001b4, 0x0000005b, 0x000001b2, 0x000500aa, 0x00000002, 0x000001b6, 0x00000022, 0x0000003b,
    0x000600a9, 0x00000003, 0x000001b7, 0x000001b6, 0x0000005a, 0x000001b5, 0x000500aa, 0x00000002,
    0x000001b8, 0x00000022, 0x0000001f, 0x000600a9, 0x00000003, 0x000001b9, 0x000001b8, 0x00000058,
    0x000001b7, 0x000500aa, 0x00000002, 0x000001ba, 0x00000022, 0x0000002b, 0x000600a9, 0x00000003,
    0x000001bb, 0x000001ba, 0x00000056, 0x000001b9, 0x000500aa, 0x00000002, 0x000001bc, 0x00000022,
    0x00000027, 0x000600a9, 0x00000003, 0x000001bd, 0x000001bc, 0x00000054, 0x000001bb, 0x000500aa,
    0x00000002, 0x000001be, 0x00000022, 0x00000023, 0x000600a9, 0x00000003, 0x000001bf, 0x000001be,
    0x00000050, 0x000001bd, 0x000500aa, 0x00000002, 0x000001c0, 0x00000022, 0x00000017, 0x000600a9,
    0x00000003, 0x000001c1, 0x000001c0, 0x00000055, 0x000001bf, 0x00060041, 0x0000000b, 0x000001c2,
    0x00000014, 0x00000017, 0x00000019, 0x0003003e, 0x000001c2, 0x000001c1, 0x000100fd, 0x00010038,
];

pub const SPIRV_MACHO_RELOC: &[u32] = &[
    0x07230203, 0x00010000, 0x00ac0210, 0x000000b1, 0x00000000, 0x00020011,
    0x00000001, 0x0003000e, 0x00000000, 0x00000001, 0x0006000f, 0x00000005,
    0x00000022, 0x6e69616d, 0x00000000, 0x00000012, 0x00060010, 0x00000022,
    0x00000011, 0x00000040, 0x00000001, 0x00000001, 0x00080005, 0x00000012,
    0x475f6c67, 0x61626f6c, 0x766e496c, 0x7461636f, 0x496e6f69, 0x00000044,
    0x00040005, 0x00000016, 0x61726150, 0x0000736d, 0x00050005, 0x00000018,
    0x61726170, 0x625f736d, 0x00006675, 0x00040005, 0x00000019, 0x61546e49,
    0x00736b73, 0x00050005, 0x0000001b, 0x745f6e69, 0x736b7361, 0x00000000,
    0x00050005, 0x0000001c, 0x616d6552, 0x6c625470, 0x00000000, 0x00050005,
    0x0000001e, 0x616d6572, 0x62745f70, 0x0000006c, 0x00050005, 0x0000001f,
    0x5274754f, 0x636f6c65, 0x00000073, 0x00050005, 0x00000021, 0x5f74756f,
    0x6f6c6572, 0x00007363, 0x00040005, 0x00000022, 0x6e69616d, 0x00000000,
    0x00030005, 0x00000024, 0x00786469, 0x00050005, 0x00000025, 0x5f6d756e,
    0x6f6c6572, 0x00007363, 0x00040005, 0x00000026, 0x65736162, 0x00000034,
    0x00040005, 0x00000027, 0x615f6e69, 0x00726464, 0x00040005, 0x00000028,
    0x775f6e69, 0x0064726f, 0x00040005, 0x00000029, 0x5f636573, 0x0066666f,
    0x00040005, 0x0000002a, 0x73616266, 0x00000065, 0x00050005, 0x0000002b,
    0x5f74756f, 0x72646461, 0x00000000, 0x00040005, 0x0000002c, 0x79735f72,
    0x0000006d, 0x00040005, 0x0000002d, 0x78655f72, 0x00000074, 0x00040005,
    0x0000002e, 0x79745f72, 0x00006570, 0x00040005, 0x0000002f, 0x5f77656e,
    0x006d7973, 0x00030005, 0x00000030, 0x00006968, 0x00030005, 0x00000031,
    0x0000316d, 0x00040005, 0x00000032, 0x6d79736e, 0x00000073, 0x00030005,
    0x00000033, 0x0000306d, 0x00050005, 0x00000034, 0x5f74756f, 0x64726f77,
    0x00000000, 0x00040005, 0x00000035, 0x65736162, 0x00000032, 0x00040047,
    0x00000012, 0x0000000b, 0x0000001c, 0x00040047, 0x00000013, 0x00000006,
    0x00000004, 0x00040047, 0x00000014, 0x00000006, 0x00000004, 0x00040047,
    0x00000015, 0x00000006, 0x00000004, 0x00050048, 0x00000016, 0x00000000,
    0x00000023, 0x00000000, 0x00030047, 0x00000016, 0x00000003, 0x00040048,
    0x00000016, 0x00000000, 0x00000018, 0x00040047, 0x00000018, 0x00000022,
    0x00000000, 0x00040047, 0x00000018, 0x00000021, 0x00000000, 0x00050048,
    0x00000019, 0x00000000, 0x00000023, 0x00000000, 0x00030047, 0x00000019,
    0x00000003, 0x00040048, 0x00000019, 0x00000000, 0x00000018, 0x00040047,
    0x0000001b, 0x00000022, 0x00000000, 0x00040047, 0x0000001b, 0x00000021,
    0x00000001, 0x00050048, 0x0000001c, 0x00000000, 0x00000023, 0x00000000,
    0x00030047, 0x0000001c, 0x00000003, 0x00040048, 0x0000001c, 0x00000000,
    0x00000018, 0x00040047, 0x0000001e, 0x00000022, 0x00000000, 0x00040047,
    0x0000001e, 0x00000021, 0x00000002, 0x00050048, 0x0000001f, 0x00000000,
    0x00000023, 0x00000000, 0x00030047, 0x0000001f, 0x00000003, 0x00040047,
    0x00000021, 0x00000022, 0x00000000, 0x00040047, 0x00000021, 0x00000021,
    0x00000003, 0x00020013, 0x00000001, 0x00030021, 0x00000002, 0x00000001,
    0x00020014, 0x00000003, 0x00040015, 0x00000004, 0x00000020, 0x00000000,
    0x00040015, 0x00000005, 0x00000020, 0x00000001, 0x00030016, 0x00000006,
    0x00000020, 0x00040017, 0x00000007, 0x00000004, 0x00000003, 0x00040017,
    0x00000008, 0x00000006, 0x00000004, 0x00040020, 0x00000009, 0x00000001,
    0x00000007, 0x00040020, 0x0000000a, 0x00000001, 0x00000004, 0x00040020,
    0x0000000b, 0x00000003, 0x00000008, 0x00040020, 0x0000000c, 0x00000007,
    0x00000004, 0x00040020, 0x0000000d, 0x00000007, 0x00000005, 0x00040020,
    0x0000000e, 0x00000007, 0x00000006, 0x00040020, 0x0000000f, 0x00000002,
    0x00000004, 0x00040020, 0x00000010, 0x00000002, 0x00000005, 0x00040020,
    0x00000011, 0x00000002, 0x00000006, 0x0004003b, 0x00000009, 0x00000012,
    0x00000001, 0x0003001d, 0x00000013, 0x00000004, 0x0003001d, 0x00000014,
    0x00000005, 0x0003001d, 0x00000015, 0x00000006, 0x0003001e, 0x00000016,
    0x00000013, 0x00040020, 0x00000017, 0x00000002, 0x00000016, 0x0004003b,
    0x00000017, 0x00000018, 0x00000002, 0x0003001e, 0x00000019, 0x00000013,
    0x00040020, 0x0000001a, 0x00000002, 0x00000019, 0x0004003b, 0x0000001a,
    0x0000001b, 0x00000002, 0x0003001e, 0x0000001c, 0x00000013, 0x00040020,
    0x0000001d, 0x00000002, 0x0000001c, 0x0004003b, 0x0000001d, 0x0000001e,
    0x00000002, 0x0003001e, 0x0000001f, 0x00000013, 0x00040020, 0x00000020,
    0x00000002, 0x0000001f, 0x0004003b, 0x00000020, 0x00000021, 0x00000002,
    0x0004002b, 0x00000004, 0x00000036, 0x00000000, 0x0004002b, 0x00000005,
    0x00000039, 0x00000000, 0x0004002b, 0x00000004, 0x00000041, 0x00000001,
    0x0004002b, 0x00000004, 0x00000046, 0x00000004, 0x0004002b, 0x00000004,
    0x00000050, 0x00000002, 0x0004002b, 0x00000004, 0x00000055, 0x00000003,
    0x0004002b, 0x00000004, 0x0000005d, 0x00ffffff, 0x0004002b, 0x00000004,
    0x00000060, 0x0000001b, 0x0004002b, 0x00000004, 0x00000064, 0x0000001c,
    0x0004002b, 0x00000004, 0x00000066, 0x0000000f, 0x0004002b, 0x00000004,
    0x0000006a, 0x0000000a, 0x0004002b, 0x00000004, 0x00000071, 0x80000000,
    0x0004002b, 0x00000004, 0x000000a3, 0xff000000, 0x00050036, 0x00000001,
    0x00000022, 0x00000000, 0x00000002, 0x000200f8, 0x00000023, 0x0004003b,
    0x0000000c, 0x00000024, 0x00000007, 0x0004003b, 0x0000000c, 0x00000025,
    0x00000007, 0x0004003b, 0x0000000c, 0x00000026, 0x00000007, 0x0004003b,
    0x0000000c, 0x00000027, 0x00000007, 0x0004003b, 0x0000000c, 0x00000028,
    0x00000007, 0x0004003b, 0x0000000c, 0x00000029, 0x00000007, 0x0004003b,
    0x0000000c, 0x0000002a, 0x00000007, 0x0004003b, 0x0000000c, 0x0000002b,
    0x00000007, 0x0004003b, 0x0000000c, 0x0000002c, 0x00000007, 0x0004003b,
    0x0000000c, 0x0000002d, 0x00000007, 0x0004003b, 0x0000000c, 0x0000002e,
    0x00000007, 0x0004003b, 0x0000000c, 0x0000002f, 0x00000007, 0x0004003b,
    0x0000000c, 0x00000030, 0x00000007, 0x0004003b, 0x0000000c, 0x00000031,
    0x00000007, 0x0004003b, 0x0000000c, 0x00000032, 0x00000007, 0x0004003b,
    0x0000000c, 0x00000033, 0x00000007, 0x0004003b, 0x0000000c, 0x00000034,
    0x00000007, 0x0004003b, 0x0000000c, 0x00000035, 0x00000007, 0x00050041,
    0x0000000a, 0x00000037, 0x00000012, 0x00000036, 0x0004003d, 0x00000004,
    0x00000038, 0x00000037, 0x0003003e, 0x00000024, 0x00000038, 0x0004007c,
    0x00000004, 0x0000003a, 0x00000039, 0x00060041, 0x0000000f, 0x0000003b,
    0x00000018, 0x00000039, 0x0000003a, 0x0004003d, 0x00000004, 0x0000003c,
    0x0000003b, 0x0003003e, 0x00000025, 0x0000003c, 0x0004003d, 0x00000004,
    0x0000003d, 0x00000024, 0x0004003d, 0x00000004, 0x0000003e, 0x00000025,
    0x000500b0, 0x00000003, 0x00000040, 0x0000003d, 0x0000003e, 0x000600a9,
    0x00000004, 0x0000003f, 0x00000040, 0x00000041, 0x00000036, 0x000500ab,
    0x00000003, 0x00000042, 0x0000003f, 0x00000036, 0x000300f7, 0x00000044,
    0x00000000, 0x000400fa, 0x00000042, 0x00000043, 0x00000044, 0x000200f8,
    0x00000043, 0x0004003d, 0x00000004, 0x00000045, 0x00000024, 0x00050084,
    0x00000004, 0x00000047, 0x00000045, 0x00000046, 0x0003003e, 0x00000026,
    0x00000047, 0x0004003d, 0x00000004, 0x00000048, 0x00000026, 0x00060041,
    0x0000000f, 0x00000049, 0x0000001b, 0x00000039, 0x00000048, 0x0004003d,
    0x00000004, 0x0000004a, 0x00000049, 0x0003003e, 0x00000027, 0x0000004a,
    0x0004003d, 0x00000004, 0x0000004b, 0x00000026, 0x00050080, 0x00000004,
    0x0000004c, 0x0000004b, 0x00000041, 0x00060041, 0x0000000f, 0x0000004d,
    0x0000001b, 0x00000039, 0x0000004c, 0x0004003d, 0x00000004, 0x0000004e,
    0x0000004d, 0x0003003e, 0x00000028, 0x0000004e, 0x0004003d, 0x00000004,
    0x0000004f, 0x00000026, 0x00050080, 0x00000004, 0x00000051, 0x0000004f,
    0x00000050, 0x00060041, 0x0000000f, 0x00000052, 0x0000001b, 0x00000039,
    0x00000051, 0x0004003d, 0x00000004, 0x00000053, 0x00000052, 0x0003003e,
    0x00000029, 0x00000053, 0x0004003d, 0x00000004, 0x00000054, 0x00000026,
    0x00050080, 0x00000004, 0x00000056, 0x00000054, 0x00000055, 0x00060041,
    0x0000000f, 0x00000057, 0x0000001b, 0x00000039, 0x00000056, 0x0004003d,
    0x00000004, 0x00000058, 0x00000057, 0x0003003e, 0x0000002a, 0x00000058,
    0x0004003d, 0x00000004, 0x00000059, 0x00000027, 0x0004003d, 0x00000004,
    0x0000005a, 0x00000029, 0x00050080, 0x00000004, 0x0000005b, 0x00000059,
    0x0000005a, 0x0003003e, 0x0000002b, 0x0000005b, 0x0004003d, 0x00000004,
    0x0000005c, 0x00000028, 0x000500c7, 0x00000004, 0x0000005e, 0x0000005c,
    0x0000005d, 0x0003003e, 0x0000002c, 0x0000005e, 0x0004003d, 0x00000004,
    0x0000005f, 0x00000028, 0x000500c2, 0x00000004, 0x00000061, 0x0000005f,
    0x00000060, 0x000500c7, 0x00000004, 0x00000062, 0x00000061, 0x00000041,
    0x0003003e, 0x0000002d, 0x00000062, 0x0004003d, 0x00000004, 0x00000063,
    0x00000028, 0x000500c2, 0x00000004, 0x00000065, 0x00000063, 0x00000064,
    0x000500c7, 0x00000004, 0x00000067, 0x00000065, 0x00000066, 0x0003003e,
    0x0000002e, 0x00000067, 0x0004003d, 0x00000004, 0x00000068, 0x0000002c,
    0x0003003e, 0x0000002f, 0x00000068, 0x0004003d, 0x00000004, 0x00000069,
    0x0000002e, 0x000500aa, 0x00000003, 0x0000006c, 0x00000069, 0x0000006a,
    0x000600a9, 0x00000004, 0x0000006b, 0x0000006c, 0x00000041, 0x00000036,
    0x000500ab, 0x00000003, 0x0000006d, 0x0000006b, 0x00000036, 0x000300f7,
    0x0000006f, 0x00000000, 0x000400fa, 0x0000006d, 0x0000006e, 0x0000006f,
    0x000200f8, 0x0000006e, 0x0004003d, 0x00000004, 0x00000070, 0x0000002a,
    0x000500c7, 0x00000004, 0x00000072, 0x00000070, 0x00000071, 0x0003003e,
    0x00000030, 0x00000072, 0x0004003d, 0x00000004, 0x00000073, 0x00000030,
    0x000500ab, 0x00000003, 0x00000075, 0x00000073, 0x00000036, 0x000600a9,
    0x00000004, 0x00000074, 0x00000075, 0x00000041, 0x00000036, 0x000500ab,
    0x00000003, 0x00000076, 0x00000074, 0x00000036, 0x000300f7, 0x00000078,
    0x00000000, 0x000400fa, 0x00000076, 0x00000077, 0x00000078, 0x000200f8,
    0x00000077, 0x0004003d, 0x00000004, 0x00000079, 0x0000002a, 0x000500c7,
    0x00000004, 0x0000007a, 0x00000079, 0x0000005d, 0x0003003e, 0x0000002f,
    0x0000007a, 0x000200f9, 0x00000078, 0x000200f8, 0x00000078, 0x000200f9,
    0x0000006f, 0x000200f8, 0x0000006f, 0x0004003d, 0x00000004, 0x0000007b,
    0x0000002e, 0x000500ab, 0x00000003, 0x0000007d, 0x0000007b, 0x0000006a,
    0x000600a9, 0x00000004, 0x0000007c, 0x0000007d, 0x00000041, 0x00000036,
    0x000500ab, 0x00000003, 0x0000007e, 0x0000007c, 0x00000036, 0x000300f7,
    0x00000080, 0x00000000, 0x000400fa, 0x0000007e, 0x0000007f, 0x00000080,
    0x000200f8, 0x0000007f, 0x0004003d, 0x00000004, 0x00000081, 0x0000002d,
    0x000500aa, 0x00000003, 0x00000083, 0x00000081, 0x00000041, 0x000600a9,
    0x00000004, 0x00000082, 0x00000083, 0x00000041, 0x00000036, 0x000500ab,
    0x00000003, 0x00000084, 0x00000082, 0x00000036, 0x000300f7, 0x00000086,
    0x00000000, 0x000400fa, 0x00000084, 0x00000085, 0x00000086, 0x000200f8,
    0x00000085, 0x0004003d, 0x00000004, 0x00000087, 0x0000002a, 0x00050080,
    0x00000004, 0x00000088, 0x00000087, 0x00000041, 0x0004003d, 0x00000004,
    0x00000089, 0x0000002c, 0x00050080, 0x00000004, 0x0000008a, 0x00000088,
    0x00000089, 0x00060041, 0x0000000f, 0x0000008b, 0x0000001e, 0x00000039,
    0x0000008a, 0x0004003d, 0x00000004, 0x0000008c, 0x0000008b, 0x0003003e,
    0x00000031, 0x0000008c, 0x0004003d, 0x00000004, 0x0000008d, 0x00000031,
    0x000500c7, 0x00000004, 0x0000008e, 0x0000008d, 0x0000005d, 0x0003003e,
    0x0000002f, 0x0000008e, 0x000200f9, 0x00000086, 0x000200f8, 0x00000086,
    0x0004003d, 0x00000004, 0x0000008f, 0x0000002d, 0x000500aa, 0x00000003,
    0x00000091, 0x0000008f, 0x00000036, 0x000600a9, 0x00000004, 0x00000090,
    0x00000091, 0x00000041, 0x00000036, 0x000500ab, 0x00000003, 0x00000092,
    0x00000090, 0x00000036, 0x000300f7, 0x00000094, 0x00000000, 0x000400fa,
    0x00000092, 0x00000093, 0x00000094, 0x000200f8, 0x00000093, 0x0004003d,
    0x00000004, 0x00000095, 0x0000002a, 0x00060041, 0x0000000f, 0x00000096,
    0x0000001e, 0x00000039, 0x00000095, 0x0004003d, 0x00000004, 0x00000097,
    0x00000096, 0x0003003e, 0x00000032, 0x00000097, 0x0004003d, 0x00000004,
    0x00000098, 0x0000002a, 0x00050080, 0x00000004, 0x00000099, 0x00000098,
    0x00000041, 0x0004003d, 0x00000004, 0x0000009a, 0x00000032, 0x00050080,
    0x00000004, 0x0000009b, 0x00000099, 0x0000009a, 0x0004003d, 0x00000004,
    0x0000009c, 0x0000002c, 0x00050080, 0x00000004, 0x0000009d, 0x0000009b,
    0x0000009c, 0x00060041, 0x0000000f, 0x0000009e, 0x0000001e, 0x00000039,
    0x0000009d, 0x0004003d, 0x00000004, 0x0000009f, 0x0000009e, 0x0003003e,
    0x00000033, 0x0000009f, 0x0004003d, 0x00000004, 0x000000a0, 0x00000033,
    0x000500c7, 0x00000004, 0x000000a1, 0x000000a0, 0x0000005d, 0x0003003e,
    0x0000002f, 0x000000a1, 0x000200f9, 0x00000094, 0x000200f8, 0x00000094,
    0x000200f9, 0x00000080, 0x000200f8, 0x00000080, 0x0004003d, 0x00000004,
    0x000000a2, 0x00000028, 0x000500c7, 0x00000004, 0x000000a4, 0x000000a2,
    0x000000a3, 0x0004003d, 0x00000004, 0x000000a5, 0x0000002f, 0x000500c7,
    0x00000004, 0x000000a6, 0x000000a5, 0x0000005d, 0x000500c5, 0x00000004,
    0x000000a7, 0x000000a4, 0x000000a6, 0x0003003e, 0x00000034, 0x000000a7,
    0x0004003d, 0x00000004, 0x000000a8, 0x00000024, 0x00050084, 0x00000004,
    0x000000a9, 0x000000a8, 0x00000050, 0x0003003e, 0x00000035, 0x000000a9,
    0x0004003d, 0x00000004, 0x000000aa, 0x00000035, 0x0004003d, 0x00000004,
    0x000000ab, 0x0000002b, 0x00060041, 0x0000000f, 0x000000ac, 0x00000021,
    0x00000039, 0x000000aa, 0x0003003e, 0x000000ac, 0x000000ab, 0x0004003d,
    0x00000004, 0x000000ad, 0x00000035, 0x00050080, 0x00000004, 0x000000ae,
    0x000000ad, 0x00000041, 0x0004003d, 0x00000004, 0x000000af, 0x00000034,
    0x00060041, 0x0000000f, 0x000000b0, 0x00000021, 0x00000039, 0x000000ae,
    0x0003003e, 0x000000b0, 0x000000af, 0x000200f9, 0x00000044, 0x000200f8,
    0x00000044, 0x000100fd, 0x00010038,
];
