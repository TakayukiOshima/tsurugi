; Tsurugi が生成した LLVM IR
target triple = "x86_64-pc-linux-gnu"

@.str.0 = private unnamed_addr constant [12 x i8] c"fib.tsr:1:51", align 1
@.str.1 = private unnamed_addr constant [33 x i8] c"attempt to subtract with overflow", align 1
@.str.2 = private unnamed_addr constant [12 x i8] c"fib.tsr:1:64", align 1
@.str.3 = private unnamed_addr constant [12 x i8] c"fib.tsr:1:47", align 1
@.str.4 = private unnamed_addr constant [28 x i8] c"attempt to add with overflow", align 1
@.str.5 = private unnamed_addr constant [1 x i8] c"\0A", align 1
@.str.6 = private unnamed_addr constant [9 x i8] c"panic at ", align 1
@.str.7 = private unnamed_addr constant [2 x i8] c": ", align 1
@.str.8 = private unnamed_addr constant [1 x i8] c"0", align 1
@.str.9 = private unnamed_addr constant [19 x i8] c"<std>/fmt.tsr:174:9", align 1
@.str.10 = private unnamed_addr constant [20 x i8] c"<std>/fmt.tsr:175:18", align 1
@.str.11 = private unnamed_addr constant [19 x i8] c"<std>/fmt.tsr:175:9", align 1
@.str.12 = private unnamed_addr constant [20 x i8] c"<std>/fmt.tsr:179:66", align 1
@.str.13 = private unnamed_addr constant [20 x i8] c"<std>/vec.tsr:163:21", align 1
@.str.14 = private unnamed_addr constant [12 x i8] c"slice index ", align 1
@.str.15 = private unnamed_addr constant [2 x i8] c"..", align 1
@.str.16 = private unnamed_addr constant [34 x i8] c" out of range for slice of length ", align 1
@.str.17 = private unnamed_addr constant [19 x i8] c"<std>/vec.tsr:24:20", align 1
@.str.18 = private unnamed_addr constant [19 x i8] c"<std>/vec.tsr:26:62", align 1
@.str.19 = private unnamed_addr constant [33 x i8] c"attempt to multiply with overflow", align 1
@.str.20 = private unnamed_addr constant [19 x i8] c"<std>/vec.tsr:36:42", align 1
@.str.21 = private unnamed_addr constant [19 x i8] c"<std>/vec.tsr:37:55", align 1
@.str.22 = private unnamed_addr constant [22 x i8] c"<std>/slice.tsr:141:13", align 1
@.str.23 = private unnamed_addr constant [22 x i8] c"<std>/slice.tsr:142:19", align 1
@.str.24 = private unnamed_addr constant [18 x i8] c"<std>/vec.tsr:49:9", align 1

declare i8 @tsr_begin_panic() nounwind
declare void @tsr_abort() nounwind noreturn
declare ptr @tsr_get_hook() nounwind
declare {i64, i1} @llvm.usub.with.overflow.i64(i64, i64)
declare {i64, i1} @llvm.uadd.with.overflow.i64(i64, i64)
declare void @tsr_write(i32, ptr, i64) nounwind
declare void @tsr_print_backtrace() nounwind
declare {i8, i1} @llvm.uadd.with.overflow.i8(i8, i8)
declare void @free(ptr) nounwind
declare {i64, i1} @llvm.umul.with.overflow.i64(i64, i64)
declare ptr @realloc(ptr, i64) nounwind
declare void @tsr_alloc_failed(i64) nounwind noreturn
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)
declare void @tsr_panic_bounds(i64, i64, ptr, i64) noreturn nounwind cold
declare void @tsr_panic_msg(ptr, i64, ptr, i64) noreturn nounwind cold

define internal void @"_Tfib.main$d1310$h9612b07b5ecb5a5"() unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [24 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t4 = alloca [8 x i8], align 8
  %t5 = alloca [1 x i8], align 1
  %t6 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  call void @"_Tstd.fmt.Formatter.new$d129$h9612b07b5ecb5a5"(ptr %t2)
  br label %bb1
bb1:
  %t7 = call i64 @"_Tfib.fib$d1309$h9612b07b5ecb5a5"(i64 35)
  store i64 %t7, ptr %t3
  br label %bb2
bb2:
  store ptr %t2, ptr %t4
  store ptr %t3, ptr %t6
  %t8 = load ptr, ptr %t6
  %t9 = load ptr, ptr %t4
  call void @"_Tstd.prim.u64.fmt$d854$h650867cc8aff8c35"(ptr %t5, ptr %t8, ptr %t9)
  br label %bb3
bb3:
  call void @"_Tstd.fmt.print_formatter$d137$h9612b07b5ecb5a5"(ptr %t2, i8 1, i8 0)
  br label %bb4
bb4:
  ret void
}

define internal void @"_Tstd.panic.panic_impl$d465$h9612b07b5ecb5a5"(ptr %a1, ptr %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [1 x i8], align 1
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [32 x i8], align 8
  %t5 = alloca [8 x i8], align 8
  %t6 = alloca [1 x i8], align 1
  %t7 = alloca [1 x i8], align 1
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [8 x i8], align 8
  %t10 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  br label %bb1
bb1:
  %t11 = call i8 @tsr_begin_panic()
  store i8 %t11, ptr %t3
  br label %bb2
bb2:
  %t12 = load i8, ptr %t3
  switch i8 %t12, label %bb3 [ i8 0, label %bb4 ]
bb3:
  call void @tsr_abort()
  unreachable
bb4:
  br label %bb5
bb5:
  call void @llvm.memcpy.p0.p0.i64(ptr %t4, ptr %a1, i64 16, i1 false)
  %t13 = getelementptr inbounds i8, ptr %t4, i64 16
  call void @llvm.memcpy.p0.p0.i64(ptr %t13, ptr %a2, i64 16, i1 false)
  %t14 = call ptr @tsr_get_hook()
  store ptr %t14, ptr %t5
  br label %bb7
bb6:
  br label %bb5
bb7:
  %t15 = load ptr, ptr %t5
  %t16 = call i8 @"_Tstd.ptr.*const_T.is_null$d1037$h88588e221e814f18"(ptr %t15)
  store i8 %t16, ptr %t7
  br label %bb8
bb8:
  %t17 = load i8, ptr %t7
  switch i8 %t17, label %bb9 [ i8 0, label %bb10 ]
bb9:
  store ptr %t4, ptr %t8
  %t18 = load ptr, ptr %t8
  call void @"_Tstd.panic.default_hook$d464$h650867cc8aff8c35"(ptr %t18)
  br label %bb12
bb10:
  %t19 = load ptr, ptr %t5
  store ptr %t19, ptr %t9
  br label %bb13
bb11:
  call void @tsr_abort()
  unreachable
bb12:
  br label %bb11
bb13:
  store ptr %t4, ptr %t10
  %t20 = load ptr, ptr %t9
  %t21 = load ptr, ptr %t10
  call void %t20(ptr %t21)
  br label %bb14
bb14:
  br label %bb11
bb15:
  br label %bb16
bb16:
  ret void
}

define internal void @"_Tstd.fmt.Formatter.new$d129$h9612b07b5ecb5a5"(ptr noalias %ret) unnamed_addr #0 {
entry:
  %t1 = alloca [24 x i8], align 8
  br label %bb0
bb0:
  call void @"_Tstd.string.String.new$d1183$h9612b07b5ecb5a5"(ptr %t1)
  br label %bb1
bb1:
  call void @llvm.memcpy.p0.p0.i64(ptr %ret, ptr %t1, i64 24, i1 false)
  br label %bb2
bb2:
  ret void
}

define internal i64 @"_Tfib.fib$d1309$h9612b07b5ecb5a5"(i64 %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [8 x i8], align 8
  %t5 = alloca [16 x i8], align 8
  %t6 = alloca [8 x i8], align 8
  %t7 = alloca [16 x i8], align 8
  %t8 = alloca [16 x i8], align 8
  store i64 %a1, ptr %t2
  br label %bb0
bb0:
  %t9 = load i64, ptr %t2
  %t11 = icmp ult i64 %t9, 2
  %t10 = zext i1 %t11 to i8
  store i8 %t10, ptr %t3
  %t12 = load i8, ptr %t3
  switch i8 %t12, label %bb1 [ i8 0, label %bb2 ]
bb1:
  %t13 = load i64, ptr %t2
  store i64 %t13, ptr %t1
  br label %bb3
bb2:
  %t14 = load i64, ptr %t2
  %t15 = call {i64, i1} @llvm.usub.with.overflow.i64(i64 %t14, i64 1)
  %t16 = extractvalue {i64, i1} %t15, 0
  %t17 = extractvalue {i64, i1} %t15, 1
  %t18 = zext i1 %t17 to i8
  store i64 %t16, ptr %t5
  %t19 = getelementptr inbounds i8, ptr %t5, i64 8
  store i8 %t18, ptr %t19
  %t20 = getelementptr inbounds i8, ptr %t5, i64 8
  %t21 = load i8, ptr %t20
  %t22 = icmp eq i8 %t21, 0
  br i1 %t22, label %bb4, label %assert22fail, !prof !0
assert22fail:
  call void @tsr_panic_msg(ptr @.str.1, i64 33, ptr @.str.0, i64 12)
  unreachable
bb3:
  %t24 = load i64, ptr %t1
  ret i64 %t24
bb4:
  %t25 = load i64, ptr %t5
  %t26 = call i64 @"_Tfib.fib$d1309$h9612b07b5ecb5a5"(i64 %t25)
  store i64 %t26, ptr %t4
  br label %bb5
bb5:
  %t27 = load i64, ptr %t2
  %t28 = call {i64, i1} @llvm.usub.with.overflow.i64(i64 %t27, i64 2)
  %t29 = extractvalue {i64, i1} %t28, 0
  %t30 = extractvalue {i64, i1} %t28, 1
  %t31 = zext i1 %t30 to i8
  store i64 %t29, ptr %t7
  %t32 = getelementptr inbounds i8, ptr %t7, i64 8
  store i8 %t31, ptr %t32
  %t33 = getelementptr inbounds i8, ptr %t7, i64 8
  %t34 = load i8, ptr %t33
  %t35 = icmp eq i8 %t34, 0
  br i1 %t35, label %bb6, label %assert35fail, !prof !0
assert35fail:
  call void @tsr_panic_msg(ptr @.str.1, i64 33, ptr @.str.2, i64 12)
  unreachable
bb6:
  %t37 = load i64, ptr %t7
  %t38 = call i64 @"_Tfib.fib$d1309$h9612b07b5ecb5a5"(i64 %t37)
  store i64 %t38, ptr %t6
  br label %bb7
bb7:
  %t39 = load i64, ptr %t4
  %t40 = load i64, ptr %t6
  %t41 = call {i64, i1} @llvm.uadd.with.overflow.i64(i64 %t39, i64 %t40)
  %t42 = extractvalue {i64, i1} %t41, 0
  %t43 = extractvalue {i64, i1} %t41, 1
  %t44 = zext i1 %t43 to i8
  store i64 %t42, ptr %t8
  %t45 = getelementptr inbounds i8, ptr %t8, i64 8
  store i8 %t44, ptr %t45
  %t46 = getelementptr inbounds i8, ptr %t8, i64 8
  %t47 = load i8, ptr %t46
  %t48 = icmp eq i8 %t47, 0
  br i1 %t48, label %bb8, label %assert48fail, !prof !0
assert48fail:
  call void @tsr_panic_msg(ptr @.str.4, i64 28, ptr @.str.3, i64 12)
  unreachable
bb8:
  %t50 = load i64, ptr %t8
  store i64 %t50, ptr %t1
  br label %bb3
}

define internal void @"_Tstd.prim.u64.fmt$d854$h650867cc8aff8c35"(ptr noalias %ret, ptr nonnull dereferenceable(8) %a1, ptr noalias nonnull dereferenceable(24) %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t4 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t1
  store ptr %a2, ptr %t2
  br label %bb0
bb0:
  %t5 = load ptr, ptr %t1
  %t6 = load i64, ptr %t5
  store i64 %t6, ptr %t3
  %t7 = load ptr, ptr %t2
  store ptr %t7, ptr %t4
  %t8 = load i64, ptr %t3
  %t9 = load ptr, ptr %t4
  call void @"_Tstd.fmt.fmt_u64$d174$h4d8e9eb8ebb1c1c6"(ptr %ret, i64 %t8, ptr %t9)
  br label %bb1
bb1:
  br label %bb2
bb2:
  ret void
}

define internal void @"_Tstd.fmt.print_formatter$d137$h9612b07b5ecb5a5"(ptr %a1, i8 %a2, i8 %a3) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [1 x i8], align 1
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [24 x i8], align 8
  %t5 = alloca [1 x i8], align 1
  %t6 = alloca [8 x i8], align 8
  %t7 = alloca [16 x i8], align 8
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [4 x i8], align 4
  %t10 = alloca [8 x i8], align 8
  %t11 = alloca [16 x i8], align 8
  %t12 = alloca [8 x i8], align 8
  %t15 = alloca [16 x i8], align 8
  %t17 = alloca [16 x i8], align 8
  %t21 = alloca [16 x i8], align 8
  store i8 %a2, ptr %t2
  store i8 %a3, ptr %t3
  br label %bb0
bb0:
  call void @llvm.memcpy.p0.p0.i64(ptr %t4, ptr %a1, i64 24, i1 false)
  %t13 = load i8, ptr %t2
  switch i8 %t13, label %bb1 [ i8 0, label %bb2 ]
bb1:
  store ptr %t4, ptr %t6
  %t14 = load ptr, ptr %t6
  store ptr @.str.5, ptr %t15
  %t16 = getelementptr inbounds i8, ptr %t15, i64 8
  store i64 1, ptr %t16
  call void @llvm.memcpy.p0.p0.i64(ptr %t17, ptr %t15, i64 16, i1 false)
  call void @"_Tstd.string.String.push_str$d1189$h650867cc8aff8c35"(ptr %t14, ptr %t17)
  br label %bb4
bb2:
  br label %bb3
bb3:
  store ptr %t4, ptr %t8
  %t18 = load ptr, ptr %t8
  call void @"_Tstd.string.String.as_str$d1187$h4d8e9eb8ebb1c1c6"(ptr %t7, ptr %t18)
  br label %bb6
bb4:
  br label %bb5
bb5:
  br label %bb3
bb6:
  %t19 = load i8, ptr %t3
  switch i8 %t19, label %bb7 [ i8 0, label %bb8 ]
bb7:
  store i32 2, ptr %t9
  br label %bb9
bb8:
  store i32 1, ptr %t9
  br label %bb9
bb9:
  br label %bb10
bb10:
  call void @llvm.memcpy.p0.p0.i64(ptr %t11, ptr %t7, i64 16, i1 false)
  br label %bb11
bb11:
  %t20 = load ptr, ptr %t11
  store ptr %t20, ptr %t10
  br label %bb12
bb12:
  call void @llvm.memcpy.p0.p0.i64(ptr %t21, ptr %t7, i64 16, i1 false)
  %t22 = call i64 @"_Tstd.str.str.len$d1128$h4d8e9eb8ebb1c1c6"(ptr %t21)
  store i64 %t22, ptr %t12
  br label %bb13
bb13:
  %t23 = load i32, ptr %t9
  %t24 = load ptr, ptr %t10
  %t25 = load i64, ptr %t12
  call void @tsr_write(i32 %t23, ptr %t24, i64 %t25)
  br label %bb14
bb14:
  br label %bb15
bb15:
  call void @"_Tdrop$hccb0982392bb9412"(ptr %t4)
  br label %bb16
bb16:
  br label %bb17
bb17:
  ret void
}

define internal i8 @"_Tstd.ptr.*const_T.is_null$d1037$h88588e221e814f18"(ptr %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  %t4 = load ptr, ptr %t2
  %t5 = ptrtoint ptr %t4 to i64
  store i64 %t5, ptr %t3
  %t6 = load i64, ptr %t3
  %t8 = icmp eq i64 %t6, 0
  %t7 = zext i1 %t8 to i8
  store i8 %t7, ptr %t1
  %t9 = load i8, ptr %t1
  ret i8 %t9
}

define internal void @"_Tstd.panic.default_hook$d464$h650867cc8aff8c35"(ptr nonnull dereferenceable(32) %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [24 x i8], align 8
  %t5 = alloca [8 x i8], align 8
  %t6 = alloca [1 x i8], align 1
  %t7 = alloca [8 x i8], align 8
  %t8 = alloca [1 x i8], align 1
  %t9 = alloca [8 x i8], align 8
  %t10 = alloca [8 x i8], align 8
  %t11 = alloca [1 x i8], align 1
  %t12 = alloca [8 x i8], align 8
  %t13 = alloca [1 x i8], align 1
  %t14 = alloca [8 x i8], align 8
  %t16 = alloca [16 x i8], align 8
  %t18 = alloca [16 x i8], align 8
  %t24 = alloca [16 x i8], align 8
  %t26 = alloca [16 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  call void @"_Tstd.fmt.Formatter.new$d129$h9612b07b5ecb5a5"(ptr %t4)
  br label %bb1
bb1:
  store ptr %t4, ptr %t5
  %t15 = load ptr, ptr %t5
  store ptr @.str.6, ptr %t16
  %t17 = getelementptr inbounds i8, ptr %t16, i64 8
  store i64 9, ptr %t17
  call void @llvm.memcpy.p0.p0.i64(ptr %t18, ptr %t16, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %t6, ptr %t15, ptr %t18)
  br label %bb2
bb2:
  store ptr %t4, ptr %t7
  %t19 = load ptr, ptr %t2
  %t20 = getelementptr inbounds i8, ptr %t19, i64 16
  store ptr %t20, ptr %t9
  %t21 = load ptr, ptr %t9
  %t22 = load ptr, ptr %t7
  call void @"_Tstd.fmt._T.fmt$d140$h7a5d1b38e19fd1c5"(ptr %t8, ptr %t21, ptr %t22)
  br label %bb3
bb3:
  store ptr %t4, ptr %t10
  %t23 = load ptr, ptr %t10
  store ptr @.str.7, ptr %t24
  %t25 = getelementptr inbounds i8, ptr %t24, i64 8
  store i64 2, ptr %t25
  call void @llvm.memcpy.p0.p0.i64(ptr %t26, ptr %t24, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %t11, ptr %t23, ptr %t26)
  br label %bb4
bb4:
  store ptr %t4, ptr %t12
  %t27 = load ptr, ptr %t2
  store ptr %t27, ptr %t14
  %t28 = load ptr, ptr %t14
  %t29 = load ptr, ptr %t12
  call void @"_Tstd.fmt._T.fmt$d140$h7a5d1b38e19fd1c5"(ptr %t13, ptr %t28, ptr %t29)
  br label %bb5
bb5:
  call void @"_Tstd.fmt.print_formatter$d137$h9612b07b5ecb5a5"(ptr %t4, i8 1, i8 1)
  br label %bb6
bb6:
  br label %bb7
bb7:
  call void @tsr_print_backtrace()
  br label %bb8
bb8:
  br label %bb9
bb9:
  ret void
}

define internal void @"_Tstd.string.String.new$d1183$h9612b07b5ecb5a5"(ptr noalias %ret) unnamed_addr #0 {
entry:
  %t1 = alloca [24 x i8], align 8
  br label %bb0
bb0:
  call void @"_Tstd.vec.Vec_T_.new$d1245$h88588e221e814f18"(ptr %t1)
  br label %bb1
bb1:
  call void @llvm.memcpy.p0.p0.i64(ptr %ret, ptr %t1, i64 24, i1 false)
  br label %bb2
bb2:
  ret void
}

define internal void @"_Tstd.fmt.fmt_u64$d174$h4d8e9eb8ebb1c1c6"(ptr noalias %ret, i64 %a1, ptr noalias nonnull dereferenceable(24) %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [1 x i8], align 1
  %t5 = alloca [8 x i8], align 8
  %t6 = alloca [20 x i8], align 1
  %t7 = alloca [8 x i8], align 8
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [1 x i8], align 1
  %t10 = alloca [1 x i8], align 1
  %t11 = alloca [1 x i8], align 1
  %t12 = alloca [1 x i8], align 1
  %t13 = alloca [1 x i8], align 1
  %t14 = alloca [16 x i8], align 8
  %t15 = alloca [1 x i8], align 1
  %t16 = alloca [8 x i8], align 8
  %t17 = alloca [1 x i8], align 1
  %t18 = alloca [2 x i8], align 1
  %t19 = alloca [8 x i8], align 8
  %t20 = alloca [1 x i8], align 1
  %t21 = alloca [1 x i8], align 1
  %t22 = alloca [8 x i8], align 8
  %t23 = alloca [16 x i8], align 8
  %t24 = alloca [8 x i8], align 8
  %t25 = alloca [8 x i8], align 8
  %t26 = alloca [16 x i8], align 8
  %t27 = alloca [16 x i8], align 8
  %t28 = alloca [16 x i8], align 8
  %t29 = alloca [16 x i8], align 8
  %t30 = alloca [16 x i8], align 8
  %t37 = alloca [16 x i8], align 8
  %t39 = alloca [16 x i8], align 8
  %t100 = alloca [16 x i8], align 8
  %t101 = alloca [16 x i8], align 8
  %t103 = alloca [16 x i8], align 8
  %t109 = alloca [16 x i8], align 8
  store i64 %a1, ptr %t1
  store ptr %a2, ptr %t2
  br label %bb0
bb0:
  %t31 = load i64, ptr %t1
  %t33 = icmp eq i64 %t31, 0
  %t32 = zext i1 %t33 to i8
  store i8 %t32, ptr %t4
  %t34 = load i8, ptr %t4
  switch i8 %t34, label %bb1 [ i8 0, label %bb2 ]
bb1:
  %t35 = load ptr, ptr %t2
  store ptr %t35, ptr %t5
  %t36 = load ptr, ptr %t5
  store ptr @.str.8, ptr %t37
  %t38 = getelementptr inbounds i8, ptr %t37, i64 8
  store i64 1, ptr %t38
  call void @llvm.memcpy.p0.p0.i64(ptr %t39, ptr %t37, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %ret, ptr %t36, ptr %t39)
  br label %bb4
bb2:
  br label %bb3
bb3:
  br label %rep39pre
rep39pre:
  br label %rep39loop
rep39loop:
  %t41 = phi i64 [0, %rep39pre], [%t42, %rep39loop]
  %t43 = mul i64 %t41, 1
  %t44 = getelementptr inbounds i8, ptr %t6, i64 %t43
  store i8 0, ptr %t44
  %t42 = add i64 %t41, 1
  %t45 = icmp ult i64 %t42, 20
  br i1 %t45, label %rep39loop, label %rep39done
rep39done:
  store i64 20, ptr %t7
  %t46 = load i64, ptr %t1
  store i64 %t46, ptr %t8
  br label %bb8
bb4:
  br label %bb5
bb5:
  ret void
bb6:
  br label %bb7
bb7:
  br label %bb3
bb8:
  %t47 = load i64, ptr %t8
  %t49 = icmp ugt i64 %t47, 0
  %t48 = zext i1 %t49 to i8
  store i8 %t48, ptr %t12
  %t50 = load i8, ptr %t12
  switch i8 %t50, label %bb10 [ i8 0, label %bb11 ]
bb9:
  store ptr %t6, ptr %t24
  %t51 = load ptr, ptr %t24
  store ptr %t51, ptr %t23
  %t52 = getelementptr inbounds i8, ptr %t23, i64 8
  store i64 20, ptr %t52
  %t53 = load ptr, ptr %t2
  store ptr %t53, ptr %t25
  br label %bb17
bb10:
  %t54 = load i64, ptr %t7
  %t55 = call {i64, i1} @llvm.usub.with.overflow.i64(i64 %t54, i64 1)
  %t56 = extractvalue {i64, i1} %t55, 0
  %t57 = extractvalue {i64, i1} %t55, 1
  %t58 = zext i1 %t57 to i8
  store i64 %t56, ptr %t14
  %t59 = getelementptr inbounds i8, ptr %t14, i64 8
  store i8 %t58, ptr %t59
  %t60 = getelementptr inbounds i8, ptr %t14, i64 8
  %t61 = load i8, ptr %t60
  %t62 = icmp eq i8 %t61, 0
  br i1 %t62, label %bb13, label %assert62fail, !prof !0
assert62fail:
  call void @tsr_panic_msg(ptr @.str.1, i64 33, ptr @.str.9, i64 19)
  unreachable
bb11:
  br label %bb9
bb12:
  br label %bb8
bb13:
  %t64 = load i64, ptr %t14
  store i64 %t64, ptr %t7
  %t65 = load i64, ptr %t8
  %t66 = urem i64 %t65, 10
  store i64 %t66, ptr %t16
  %t67 = load i64, ptr %t16
  %t68 = trunc i64 %t67 to i8
  store i8 %t68, ptr %t17
  %t69 = load i8, ptr %t17
  %t70 = call {i8, i1} @llvm.uadd.with.overflow.i8(i8 %t69, i8 48)
  %t71 = extractvalue {i8, i1} %t70, 0
  %t72 = extractvalue {i8, i1} %t70, 1
  %t73 = zext i1 %t72 to i8
  store i8 %t71, ptr %t18
  %t74 = getelementptr inbounds i8, ptr %t18, i64 1
  store i8 %t73, ptr %t74
  %t75 = getelementptr inbounds i8, ptr %t18, i64 1
  %t76 = load i8, ptr %t75
  %t77 = icmp eq i8 %t76, 0
  br i1 %t77, label %bb14, label %assert77fail, !prof !0
assert77fail:
  call void @tsr_panic_msg(ptr @.str.4, i64 28, ptr @.str.10, i64 20)
  unreachable
bb14:
  %t79 = load i64, ptr %t7
  store i64 %t79, ptr %t19
  %t80 = load i64, ptr %t19
  %t82 = icmp ult i64 %t80, 20
  %t81 = zext i1 %t82 to i8
  store i8 %t81, ptr %t20
  %t83 = load i8, ptr %t20
  %t84 = icmp ne i8 %t83, 0
  br i1 %t84, label %bb15, label %assert84fail, !prof !0
assert84fail:
  %t86 = load i64, ptr %t19
  call void @tsr_panic_bounds(i64 %t86, i64 20, ptr @.str.11, i64 19)
  unreachable
bb15:
  %t87 = load i64, ptr %t19
  %t88 = mul i64 %t87, 1
  %t89 = getelementptr inbounds i8, ptr %t6, i64 %t88
  %t90 = load i8, ptr %t18
  store i8 %t90, ptr %t89
  %t91 = load i64, ptr %t8
  %t92 = udiv i64 %t91, 10
  store i64 %t92, ptr %t22
  %t93 = load i64, ptr %t22
  store i64 %t93, ptr %t8
  br label %bb12
bb16:
  br label %bb12
bb17:
  %t94 = load ptr, ptr %t23
  %t95 = getelementptr inbounds i8, ptr %t23, i64 8
  %t96 = load i64, ptr %t95
  store ptr %t94, ptr %t27
  %t97 = getelementptr inbounds i8, ptr %t27, i64 8
  store i64 %t96, ptr %t97
  %t98 = load i64, ptr %t7
  store i64 %t98, ptr %t28
  %t99 = getelementptr inbounds i8, ptr %t28, i64 8
  store i64 20, ptr %t99
  call void @llvm.memcpy.p0.p0.i64(ptr %t100, ptr %t28, i64 16, i1 false)
  store ptr @.str.12, ptr %t101
  %t102 = getelementptr inbounds i8, ptr %t101, i64 8
  store i64 20, ptr %t102
  call void @llvm.memcpy.p0.p0.i64(ptr %t103, ptr %t101, i64 16, i1 false)
  call void @"_Tstd.slice.__T.index$d1109$hc0568d51bea3263f"(ptr %t29, ptr %t27, ptr %t100, ptr %t103)
  br label %bb18
bb18:
  %t104 = load ptr, ptr %t29
  %t105 = getelementptr inbounds i8, ptr %t29, i64 8
  %t106 = load i64, ptr %t105
  store ptr %t104, ptr %t30
  %t107 = getelementptr inbounds i8, ptr %t30, i64 8
  store i64 %t106, ptr %t107
  call void @llvm.memcpy.p0.p0.i64(ptr %t26, ptr %t30, i64 16, i1 false)
  br label %bb19
bb19:
  br label %bb20
bb20:
  %t108 = load ptr, ptr %t25
  call void @llvm.memcpy.p0.p0.i64(ptr %t109, ptr %t26, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %ret, ptr %t108, ptr %t109)
  br label %bb21
bb21:
  br label %bb22
bb22:
  ret void
}

define internal void @"_Tstd.string.String.push_str$d1189$h650867cc8aff8c35"(ptr noalias nonnull dereferenceable(24) %a1, ptr %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t4 = alloca [16 x i8], align 8
  %t6 = alloca [16 x i8], align 8
  %t8 = alloca [16 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  %t5 = load ptr, ptr %t2
  store ptr %t5, ptr %t3
  call void @llvm.memcpy.p0.p0.i64(ptr %t6, ptr %a2, i64 16, i1 false)
  call void @"_Tstd.str.str.as_bytes$d1130$h4d8e9eb8ebb1c1c6"(ptr %t4, ptr %t6)
  br label %bb1
bb1:
  %t7 = load ptr, ptr %t3
  call void @llvm.memcpy.p0.p0.i64(ptr %t8, ptr %t4, i64 16, i1 false)
  call void @"_Tstd.vec.Vec_T_.extend_from_slice$d1266$h945535c164436674"(ptr %t7, ptr %t8)
  br label %bb2
bb2:
  br label %bb3
bb3:
  ret void
}

define internal void @"_Tstd.string.String.as_str$d1187$h4d8e9eb8ebb1c1c6"(ptr noalias %ret, ptr nonnull dereferenceable(24) %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [16 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t1
  br label %bb0
bb0:
  br label %bb1
bb1:
  %t4 = load ptr, ptr %t1
  store ptr %t4, ptr %t3
  %t5 = load ptr, ptr %t3
  call void @"_Tstd.vec.Vec_T_.as_slice$d1253$hc0568d51bea3263f"(ptr %t2, ptr %t5)
  br label %bb2
bb2:
  call void @llvm.memcpy.p0.p0.i64(ptr %ret, ptr %t2, i64 16, i1 false)
  br label %bb3
bb3:
  br label %bb4
bb4:
  ret void
}

define internal i64 @"_Tstd.str.str.len$d1128$h4d8e9eb8ebb1c1c6"(ptr %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [16 x i8], align 8
  %t3 = alloca [16 x i8], align 8
  br label %bb0
bb0:
  call void @llvm.memcpy.p0.p0.i64(ptr %t2, ptr %a1, i64 16, i1 false)
  br label %bb1
bb1:
  call void @llvm.memcpy.p0.p0.i64(ptr %t3, ptr %t2, i64 16, i1 false)
  %t4 = call i64 @"_Tstd.slice.__T.len$d1089$hc0568d51bea3263f"(ptr %t3)
  store i64 %t4, ptr %t1
  br label %bb2
bb2:
  %t5 = load i64, ptr %t1
  ret i64 %t5
}

define internal void @"_Tstd.vec.Vec_T_.drop$d1274$hc0568d51bea3263f"(ptr noalias nonnull dereferenceable(24) %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [1 x i8], align 1
  %t5 = alloca [8 x i8], align 8
  %t6 = alloca [1 x i8], align 1
  %t7 = alloca [1 x i8], align 1
  %t8 = alloca [1 x i8], align 1
  %t9 = alloca [1 x i8], align 1
  %t10 = alloca [8 x i8], align 8
  %t11 = alloca [1 x i8], align 1
  %t12 = alloca [16 x i8], align 8
  %t13 = alloca [1 x i8], align 1
  %t14 = alloca [1 x i8], align 1
  %t15 = alloca [8 x i8], align 8
  %t16 = alloca [1 x i8], align 1
  %t17 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  br label %bb1
bb1:
  store i8 0, ptr %t4
  br label %bb2
bb2:
  %t18 = load i8, ptr %t4
  switch i8 %t18, label %bb3 [ i8 0, label %bb4 ]
bb3:
  store i64 0, ptr %t5
  br label %bb6
bb4:
  br label %bb5
bb5:
  %t19 = load ptr, ptr %t2
  %t20 = getelementptr inbounds i8, ptr %t19, i64 8
  %t21 = load i64, ptr %t20
  %t23 = icmp ugt i64 %t21, 0
  %t22 = zext i1 %t23 to i8
  store i8 %t22, ptr %t14
  %t24 = load i8, ptr %t14
  switch i8 %t24, label %bb15 [ i8 0, label %bb16 ]
bb6:
  %t25 = load i64, ptr %t5
  %t26 = load ptr, ptr %t2
  %t27 = getelementptr inbounds i8, ptr %t26, i64 16
  %t28 = load i64, ptr %t27
  %t30 = icmp ult i64 %t25, %t28
  %t29 = zext i1 %t30 to i8
  store i8 %t29, ptr %t8
  %t31 = load i8, ptr %t8
  switch i8 %t31, label %bb8 [ i8 0, label %bb9 ]
bb7:
  br label %bb5
bb8:
  %t32 = load ptr, ptr %t2
  %t33 = load ptr, ptr %t32
  %t34 = load i64, ptr %t5
  %t35 = call ptr @"_Tstd.ptr.*mut_T.add$d1040$h88588e221e814f18"(ptr %t33, i64 %t34)
  store ptr %t35, ptr %t10
  br label %bb11
bb9:
  br label %bb7
bb10:
  br label %bb6
bb11:
  br label %bb12
bb12:
  %t36 = load i64, ptr %t5
  %t37 = call {i64, i1} @llvm.uadd.with.overflow.i64(i64 %t36, i64 1)
  %t38 = extractvalue {i64, i1} %t37, 0
  %t39 = extractvalue {i64, i1} %t37, 1
  %t40 = zext i1 %t39 to i8
  store i64 %t38, ptr %t12
  %t41 = getelementptr inbounds i8, ptr %t12, i64 8
  store i8 %t40, ptr %t41
  %t42 = getelementptr inbounds i8, ptr %t12, i64 8
  %t43 = load i8, ptr %t42
  %t44 = icmp eq i8 %t43, 0
  br i1 %t44, label %bb13, label %assert44fail, !prof !0
assert44fail:
  call void @tsr_panic_msg(ptr @.str.4, i64 28, ptr @.str.13, i64 20)
  unreachable
bb13:
  %t46 = load i64, ptr %t12
  store i64 %t46, ptr %t5
  br label %bb10
bb14:
  br label %bb10
bb15:
  store i64 1, ptr %t15
  br label %bb18
bb16:
  store i8 0, ptr %t13
  br label %bb17
bb17:
  %t47 = load i8, ptr %t13
  switch i8 %t47, label %bb19 [ i8 0, label %bb20 ]
bb18:
  %t48 = load i64, ptr %t15
  %t50 = icmp ugt i64 %t48, 0
  %t49 = zext i1 %t50 to i8
  store i8 %t49, ptr %t16
  %t51 = load i8, ptr %t16
  store i8 %t51, ptr %t13
  br label %bb17
bb19:
  %t52 = load ptr, ptr %t2
  %t53 = load ptr, ptr %t52
  store ptr %t53, ptr %t17
  %t54 = load ptr, ptr %t17
  call void @free(ptr %t54)
  br label %bb22
bb20:
  br label %bb21
bb21:
  br label %bb23
bb22:
  br label %bb21
bb23:
  ret void
}

define internal void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr noalias %ret, ptr noalias nonnull dereferenceable(24) %a1, ptr %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [1 x i8], align 1
  %t3 = alloca [8 x i8], align 8
  %t4 = alloca [1 x i8], align 1
  %t7 = alloca [16 x i8], align 8
  store ptr %a1, ptr %t1
  br label %bb0
bb0:
  %t5 = load ptr, ptr %t1
  store ptr %t5, ptr %t3
  %t6 = load ptr, ptr %t3
  call void @llvm.memcpy.p0.p0.i64(ptr %t7, ptr %a2, i64 16, i1 false)
  call void @"_Tstd.string.String.push_str$d1189$h650867cc8aff8c35"(ptr %t6, ptr %t7)
  br label %bb1
bb1:
  br label %bb2
bb2:
  %t8 = getelementptr inbounds i8, ptr %ret, i64 1
  store i8 0, ptr %ret
  ret void
}

define internal void @"_Tstd.fmt._T.fmt$d140$h7a5d1b38e19fd1c5"(ptr noalias %ret, ptr nonnull dereferenceable(16) %a1, ptr noalias nonnull dereferenceable(24) %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t6 = alloca [16 x i8], align 8
  store ptr %a1, ptr %t1
  store ptr %a2, ptr %t2
  br label %bb0
bb0:
  %t4 = load ptr, ptr %t2
  store ptr %t4, ptr %t3
  %t5 = load ptr, ptr %t1
  call void @llvm.memcpy.p0.p0.i64(ptr %t6, ptr %t5, i64 16, i1 false)
  %t7 = load ptr, ptr %t3
  call void @"_Tstd.fmt.str.fmt$d148$h650867cc8aff8c35"(ptr %ret, ptr %t6, ptr %t7)
  br label %bb1
bb1:
  br label %bb2
bb2:
  ret void
}

define internal void @"_Tstd.vec.Vec_T_.new$d1245$h88588e221e814f18"(ptr noalias %ret) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  %t2 = call ptr @"_Tstd.ptr.dangling$d1046$h88588e221e814f18"()
  store ptr %t2, ptr %t1
  br label %bb1
bb1:
  %t3 = load ptr, ptr %t1
  store ptr %t3, ptr %ret
  %t4 = getelementptr inbounds i8, ptr %ret, i64 8
  store i64 0, ptr %t4
  %t5 = getelementptr inbounds i8, ptr %ret, i64 16
  store i64 0, ptr %t5
  ret void
}

define internal void @"_Tstd.slice.__T.index$d1109$hc0568d51bea3263f"(ptr noalias %ret, ptr %a1, ptr %a2, ptr %a3) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [1 x i8], align 1
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [8 x i8], align 8
  %t5 = alloca [1 x i8], align 1
  %t6 = alloca [24 x i8], align 8
  %t7 = alloca [8 x i8], align 8
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [1 x i8], align 1
  %t10 = alloca [8 x i8], align 8
  %t11 = alloca [1 x i8], align 1
  %t12 = alloca [8 x i8], align 8
  %t13 = alloca [8 x i8], align 8
  %t14 = alloca [1 x i8], align 1
  %t15 = alloca [8 x i8], align 8
  %t16 = alloca [1 x i8], align 1
  %t17 = alloca [8 x i8], align 8
  %t18 = alloca [8 x i8], align 8
  %t19 = alloca [1 x i8], align 1
  %t20 = alloca [8 x i8], align 8
  %t21 = alloca [1 x i8], align 1
  %t22 = alloca [8 x i8], align 8
  %t23 = alloca [1 x i8], align 1
  %t24 = alloca [8 x i8], align 8
  %t25 = alloca [8 x i8], align 8
  %t26 = alloca [16 x i8], align 8
  %t33 = alloca [16 x i8], align 8
  %t42 = alloca [16 x i8], align 8
  %t45 = alloca [16 x i8], align 8
  %t47 = alloca [16 x i8], align 8
  %t51 = alloca [16 x i8], align 8
  %t53 = alloca [16 x i8], align 8
  %t58 = alloca [16 x i8], align 8
  %t60 = alloca [16 x i8], align 8
  %t63 = alloca [16 x i8], align 8
  %t64 = alloca [16 x i8], align 8
  br label %bb0
bb0:
  %t27 = load i64, ptr %a2
  %t28 = getelementptr inbounds i8, ptr %a2, i64 8
  %t29 = load i64, ptr %t28
  %t31 = icmp ugt i64 %t27, %t29
  %t30 = zext i1 %t31 to i8
  store i8 %t30, ptr %t3
  %t32 = load i8, ptr %t3
  switch i8 %t32, label %bb2 [ i8 0, label %bb1 ]
bb1:
  call void @llvm.memcpy.p0.p0.i64(ptr %t33, ptr %a1, i64 16, i1 false)
  %t34 = call i64 @"_Tstd.slice.__T.len$d1089$hc0568d51bea3263f"(ptr %t33)
  store i64 %t34, ptr %t4
  br label %bb4
bb2:
  store i8 1, ptr %t2
  br label %bb3
bb3:
  %t35 = load i8, ptr %t2
  switch i8 %t35, label %bb5 [ i8 0, label %bb6 ]
bb4:
  %t36 = getelementptr inbounds i8, ptr %a2, i64 8
  %t37 = load i64, ptr %t36
  %t38 = load i64, ptr %t4
  %t40 = icmp ugt i64 %t37, %t38
  %t39 = zext i1 %t40 to i8
  store i8 %t39, ptr %t5
  %t41 = load i8, ptr %t5
  store i8 %t41, ptr %t2
  br label %bb3
bb5:
  call void @"_Tstd.fmt.Formatter.new$d129$h9612b07b5ecb5a5"(ptr %t6)
  br label %bb8
bb6:
  br label %bb7
bb7:
  br label %bb17
bb8:
  call void @llvm.memcpy.p0.p0.i64(ptr %t42, ptr %a1, i64 16, i1 false)
  %t43 = call i64 @"_Tstd.slice.__T.len$d1089$hc0568d51bea3263f"(ptr %t42)
  store i64 %t43, ptr %t7
  br label %bb9
bb9:
  store ptr %t6, ptr %t8
  %t44 = load ptr, ptr %t8
  store ptr @.str.14, ptr %t45
  %t46 = getelementptr inbounds i8, ptr %t45, i64 8
  store i64 12, ptr %t46
  call void @llvm.memcpy.p0.p0.i64(ptr %t47, ptr %t45, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %t9, ptr %t44, ptr %t47)
  br label %bb10
bb10:
  store ptr %t6, ptr %t10
  store ptr %a2, ptr %t12
  %t48 = load ptr, ptr %t12
  %t49 = load ptr, ptr %t10
  call void @"_Tstd.prim.usize.fmt$d938$h650867cc8aff8c35"(ptr %t11, ptr %t48, ptr %t49)
  br label %bb11
bb11:
  store ptr %t6, ptr %t13
  %t50 = load ptr, ptr %t13
  store ptr @.str.15, ptr %t51
  %t52 = getelementptr inbounds i8, ptr %t51, i64 8
  store i64 2, ptr %t52
  call void @llvm.memcpy.p0.p0.i64(ptr %t53, ptr %t51, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %t14, ptr %t50, ptr %t53)
  br label %bb12
bb12:
  store ptr %t6, ptr %t15
  %t54 = getelementptr inbounds i8, ptr %a2, i64 8
  store ptr %t54, ptr %t17
  %t55 = load ptr, ptr %t17
  %t56 = load ptr, ptr %t15
  call void @"_Tstd.prim.usize.fmt$d938$h650867cc8aff8c35"(ptr %t16, ptr %t55, ptr %t56)
  br label %bb13
bb13:
  store ptr %t6, ptr %t18
  %t57 = load ptr, ptr %t18
  store ptr @.str.16, ptr %t58
  %t59 = getelementptr inbounds i8, ptr %t58, i64 8
  store i64 34, ptr %t59
  call void @llvm.memcpy.p0.p0.i64(ptr %t60, ptr %t58, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %t19, ptr %t57, ptr %t60)
  br label %bb14
bb14:
  store ptr %t6, ptr %t20
  store ptr %t7, ptr %t22
  %t61 = load ptr, ptr %t22
  %t62 = load ptr, ptr %t20
  call void @"_Tstd.prim.usize.fmt$d938$h650867cc8aff8c35"(ptr %t21, ptr %t61, ptr %t62)
  br label %bb15
bb15:
  call void @llvm.memcpy.p0.p0.i64(ptr %t63, ptr %a3, i64 16, i1 false)
  call void @"_Tstd.panic.panic_formatter$d466$h4d8e9eb8ebb1c1c6"(ptr %t6, ptr %t63)
  unreachable
bb16:
  br label %bb7
bb17:
  call void @llvm.memcpy.p0.p0.i64(ptr %t64, ptr %a1, i64 16, i1 false)
  %t65 = call ptr @"_Tstd.slice.__T.as_ptr$d1091$hc0568d51bea3263f"(ptr %t64)
  store ptr %t65, ptr %t25
  br label %bb18
bb18:
  %t66 = load ptr, ptr %t25
  %t67 = load i64, ptr %a2
  %t68 = call ptr @"_Tstd.ptr.*const_T.add$d1036$h88588e221e814f18"(ptr %t66, i64 %t67)
  store ptr %t68, ptr %t24
  br label %bb19
bb19:
  %t69 = getelementptr inbounds i8, ptr %a2, i64 8
  %t70 = load i64, ptr %t69
  %t71 = load i64, ptr %a2
  %t72 = call {i64, i1} @llvm.usub.with.overflow.i64(i64 %t70, i64 %t71)
  %t73 = extractvalue {i64, i1} %t72, 0
  %t74 = extractvalue {i64, i1} %t72, 1
  %t75 = zext i1 %t74 to i8
  store i64 %t73, ptr %t26
  %t76 = getelementptr inbounds i8, ptr %t26, i64 8
  store i8 %t75, ptr %t76
  %t77 = getelementptr inbounds i8, ptr %t26, i64 8
  %t78 = load i8, ptr %t77
  %t79 = icmp eq i8 %t78, 0
  br i1 %t79, label %bb20, label %assert79fail, !prof !0
assert79fail:
  %t81 = load ptr, ptr %a3
  %t82 = getelementptr inbounds i8, ptr %a3, i64 8
  %t83 = load i64, ptr %t82
  call void @tsr_panic_msg(ptr @.str.1, i64 33, ptr %t81, i64 %t83)
  unreachable
bb20:
  %t84 = load ptr, ptr %t24
  %t85 = load i64, ptr %t26
  store ptr %t84, ptr %ret
  %t86 = getelementptr inbounds i8, ptr %ret, i64 8
  store i64 %t85, ptr %t86
  br label %bb21
bb21:
  br label %bb22
bb22:
  ret void
}

define internal void @"_Tstd.str.str.as_bytes$d1130$h4d8e9eb8ebb1c1c6"(ptr noalias %ret, ptr %a1) unnamed_addr #0 {
entry:
  br label %bb0
bb0:
  call void @llvm.memcpy.p0.p0.i64(ptr %ret, ptr %a1, i64 16, i1 false)
  br label %bb1
bb1:
  ret void
}

define internal void @"_Tstd.vec.Vec_T_.extend_from_slice$d1266$h945535c164436674"(ptr noalias nonnull dereferenceable(24) %a1, ptr %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [8 x i8], align 8
  %t5 = alloca [8 x i8], align 8
  %t6 = alloca [24 x i8], align 8
  %t7 = alloca [8 x i8], align 8
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [4 x i8], align 4
  %t10 = alloca [8 x i8], align 8
  %t11 = alloca [8 x i8], align 8
  %t12 = alloca [1 x i8], align 1
  %t13 = alloca [8 x i8], align 8
  %t14 = alloca [1 x i8], align 1
  %t16 = alloca [16 x i8], align 8
  %t20 = alloca [16 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  %t15 = load ptr, ptr %t2
  store ptr %t15, ptr %t4
  call void @llvm.memcpy.p0.p0.i64(ptr %t16, ptr %a2, i64 16, i1 false)
  %t17 = call i64 @"_Tstd.slice.__T.len$d1089$hc0568d51bea3263f"(ptr %t16)
  store i64 %t17, ptr %t5
  br label %bb1
bb1:
  %t18 = load ptr, ptr %t4
  %t19 = load i64, ptr %t5
  call void @"_Tstd.vec.Vec_T_.reserve$d1250$hc0568d51bea3263f"(ptr %t18, i64 %t19)
  br label %bb2
bb2:
  br label %bb3
bb3:
  call void @llvm.memcpy.p0.p0.i64(ptr %t20, ptr %a2, i64 16, i1 false)
  call void @"_Tstd.slice.__T.iter$d1095$hc0568d51bea3263f"(ptr %t6, ptr %t20)
  br label %bb4
bb4:
  br label %bb5
bb5:
  store ptr %t6, ptr %t8
  %t21 = load ptr, ptr %t8
  %t22 = call ptr @"_Tstd.slice.Iter_'0__T_.next$d1121$hc41eecf9157d39fc"(ptr %t21)
  store ptr %t22, ptr %t7
  br label %bb7
bb6:
  ret void
bb7:
  %t23 = load ptr, ptr %t7
  %t24 = icmp eq ptr %t23, null
  %t25 = select i1 %t24, i32 0, i32 1
  store i32 %t25, ptr %t9
  %t26 = load i32, ptr %t9
  switch i32 %t26, label %bb6 [ i32 1, label %bb8 ]
bb8:
  %t27 = load ptr, ptr %t7
  store ptr %t27, ptr %t10
  %t28 = load ptr, ptr %t10
  store ptr %t28, ptr %t11
  %t29 = load ptr, ptr %t2
  store ptr %t29, ptr %t13
  %t30 = load ptr, ptr %t11
  %t31 = call i8 @"_Tstd.prim.u8.clone$d732$h4d8e9eb8ebb1c1c6"(ptr %t30)
  store i8 %t31, ptr %t14
  br label %bb9
bb9:
  %t32 = load ptr, ptr %t13
  %t33 = load i8, ptr %t14
  call void @"_Tstd.vec.Vec_T_.push$d1251$hc0568d51bea3263f"(ptr %t32, i8 %t33)
  br label %bb10
bb10:
  br label %bb11
bb11:
  br label %bb12
bb12:
  br label %bb5
}

define internal void @"_Tstd.vec.Vec_T_.as_slice$d1253$hc0568d51bea3263f"(ptr noalias %ret, ptr nonnull dereferenceable(24) %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t1
  br label %bb0
bb0:
  br label %bb1
bb1:
  %t3 = load ptr, ptr %t1
  %t4 = load ptr, ptr %t3
  store ptr %t4, ptr %t2
  %t5 = load ptr, ptr %t2
  %t6 = load ptr, ptr %t1
  %t7 = getelementptr inbounds i8, ptr %t6, i64 16
  %t8 = load i64, ptr %t7
  store ptr %t5, ptr %ret
  %t9 = getelementptr inbounds i8, ptr %ret, i64 8
  store i64 %t8, ptr %t9
  br label %bb2
bb2:
  br label %bb3
bb3:
  ret void
}

define internal i64 @"_Tstd.slice.__T.len$d1089$hc0568d51bea3263f"(ptr %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  %t2 = getelementptr inbounds i8, ptr %a1, i64 8
  %t3 = load i64, ptr %t2
  store i64 %t3, ptr %t1
  br label %bb1
bb1:
  %t4 = load i64, ptr %t1
  ret i64 %t4
}

define internal ptr @"_Tstd.ptr.*mut_T.add$d1040$h88588e221e814f18"(ptr %a1, i64 %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t2
  store i64 %a2, ptr %t3
  br label %bb0
bb0:
  %t4 = load ptr, ptr %t2
  %t5 = load i64, ptr %t3
  %t6 = mul i64 %t5, 1
  %t7 = getelementptr i8, ptr %t4, i64 %t6
  store ptr %t7, ptr %t1
  br label %bb1
bb1:
  %t8 = load ptr, ptr %t1
  ret ptr %t8
}

define internal void @"_Tstd.fmt.str.fmt$d148$h650867cc8aff8c35"(ptr noalias %ret, ptr %a1, ptr noalias nonnull dereferenceable(24) %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t5 = alloca [16 x i8], align 8
  store ptr %a2, ptr %t1
  br label %bb0
bb0:
  %t3 = load ptr, ptr %t1
  store ptr %t3, ptr %t2
  %t4 = load ptr, ptr %t2
  call void @llvm.memcpy.p0.p0.i64(ptr %t5, ptr %a1, i64 16, i1 false)
  call void @"_Tstd.fmt.Formatter.write_str$d130$h650867cc8aff8c35"(ptr %ret, ptr %t4, ptr %t5)
  br label %bb1
bb1:
  br label %bb2
bb2:
  ret void
}

define internal ptr @"_Tstd.ptr.dangling$d1046$h88588e221e814f18"() unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  store i64 1, ptr %t2
  br label %bb1
bb1:
  %t3 = load i64, ptr %t2
  %t4 = inttoptr i64 %t3 to ptr
  store ptr %t4, ptr %t1
  %t5 = load ptr, ptr %t1
  ret ptr %t5
}

define internal void @"_Tstd.prim.usize.fmt$d938$h650867cc8aff8c35"(ptr noalias %ret, ptr nonnull dereferenceable(8) %a1, ptr noalias nonnull dereferenceable(24) %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t4 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t1
  store ptr %a2, ptr %t2
  br label %bb0
bb0:
  %t5 = load ptr, ptr %t1
  %t6 = load i64, ptr %t5
  store i64 %t6, ptr %t3
  %t7 = load ptr, ptr %t2
  store ptr %t7, ptr %t4
  %t8 = load i64, ptr %t3
  %t9 = load ptr, ptr %t4
  call void @"_Tstd.fmt.fmt_u64$d174$h4d8e9eb8ebb1c1c6"(ptr %ret, i64 %t8, ptr %t9)
  br label %bb1
bb1:
  br label %bb2
bb2:
  ret void
}

define internal void @"_Tstd.panic.panic_formatter$d466$h4d8e9eb8ebb1c1c6"(ptr %a1, ptr %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [16 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t5 = alloca [16 x i8], align 8
  %t6 = alloca [16 x i8], align 8
  br label %bb0
bb0:
  store ptr %a1, ptr %t3
  %t4 = load ptr, ptr %t3
  call void @"_Tstd.fmt.Formatter.as_str$d132$h4d8e9eb8ebb1c1c6"(ptr %t2, ptr %t4)
  br label %bb1
bb1:
  call void @llvm.memcpy.p0.p0.i64(ptr %t5, ptr %t2, i64 16, i1 false)
  call void @llvm.memcpy.p0.p0.i64(ptr %t6, ptr %a2, i64 16, i1 false)
  call void @"_Tstd.panic.panic_impl$d465$h650867cc8aff8c35"(ptr %t5, ptr %t6)
  unreachable
bb2:
  br label %bb3
bb3:
  ret void
}

define internal ptr @"_Tstd.slice.__T.as_ptr$d1091$hc0568d51bea3263f"(ptr %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  %t2 = load ptr, ptr %a1
  store ptr %t2, ptr %t1
  br label %bb1
bb1:
  %t3 = load ptr, ptr %t1
  ret ptr %t3
}

define internal ptr @"_Tstd.ptr.*const_T.add$d1036$h88588e221e814f18"(ptr %a1, i64 %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t2
  store i64 %a2, ptr %t3
  br label %bb0
bb0:
  %t4 = load ptr, ptr %t2
  %t5 = load i64, ptr %t3
  %t6 = mul i64 %t5, 1
  %t7 = getelementptr i8, ptr %t4, i64 %t6
  store ptr %t7, ptr %t1
  br label %bb1
bb1:
  %t8 = load ptr, ptr %t1
  ret ptr %t8
}

define internal void @"_Tstd.vec.Vec_T_.reserve$d1250$hc0568d51bea3263f"(ptr noalias nonnull dereferenceable(24) %a1, i64 %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t4 = alloca [8 x i8], align 8
  %t5 = alloca [16 x i8], align 8
  %t6 = alloca [1 x i8], align 1
  %t7 = alloca [1 x i8], align 1
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [1 x i8], align 1
  %t10 = alloca [16 x i8], align 8
  %t11 = alloca [1 x i8], align 1
  %t12 = alloca [1 x i8], align 1
  %t13 = alloca [1 x i8], align 1
  %t14 = alloca [8 x i8], align 8
  %t15 = alloca [1 x i8], align 1
  %t16 = alloca [1 x i8], align 1
  %t17 = alloca [1 x i8], align 1
  %t18 = alloca [1 x i8], align 1
  %t19 = alloca [8 x i8], align 8
  %t20 = alloca [1 x i8], align 1
  %t21 = alloca [8 x i8], align 8
  %t22 = alloca [16 x i8], align 8
  %t23 = alloca [1 x i8], align 1
  %t24 = alloca [1 x i8], align 1
  %t25 = alloca [16 x i8], align 8
  %t26 = alloca [1 x i8], align 1
  %t27 = alloca [8 x i8], align 8
  %t28 = alloca [1 x i8], align 1
  store ptr %a1, ptr %t2
  store i64 %a2, ptr %t3
  br label %bb0
bb0:
  %t29 = load ptr, ptr %t2
  %t30 = getelementptr inbounds i8, ptr %t29, i64 16
  %t31 = load i64, ptr %t30
  %t32 = load i64, ptr %t3
  %t33 = call {i64, i1} @llvm.uadd.with.overflow.i64(i64 %t31, i64 %t32)
  %t34 = extractvalue {i64, i1} %t33, 0
  %t35 = extractvalue {i64, i1} %t33, 1
  %t36 = zext i1 %t35 to i8
  store i64 %t34, ptr %t5
  %t37 = getelementptr inbounds i8, ptr %t5, i64 8
  store i8 %t36, ptr %t37
  %t38 = getelementptr inbounds i8, ptr %t5, i64 8
  %t39 = load i8, ptr %t38
  %t40 = icmp eq i8 %t39, 0
  br i1 %t40, label %bb1, label %assert40fail, !prof !0
assert40fail:
  call void @tsr_panic_msg(ptr @.str.4, i64 28, ptr @.str.17, i64 19)
  unreachable
bb1:
  %t42 = load i64, ptr %t5
  store i64 %t42, ptr %t4
  %t43 = load i64, ptr %t4
  %t44 = load ptr, ptr %t2
  %t45 = getelementptr inbounds i8, ptr %t44, i64 8
  %t46 = load i64, ptr %t45
  %t48 = icmp ule i64 %t43, %t46
  %t47 = zext i1 %t48 to i8
  store i8 %t47, ptr %t7
  %t49 = load i8, ptr %t7
  switch i8 %t49, label %bb2 [ i8 0, label %bb3 ]
bb2:
  ret void
bb3:
  br label %bb4
bb4:
  %t50 = load ptr, ptr %t2
  %t51 = getelementptr inbounds i8, ptr %t50, i64 8
  %t52 = load i64, ptr %t51
  %t54 = icmp eq i64 %t52, 0
  %t53 = zext i1 %t54 to i8
  store i8 %t53, ptr %t9
  %t55 = load i8, ptr %t9
  switch i8 %t55, label %bb6 [ i8 0, label %bb7 ]
bb5:
  br label %bb4
bb6:
  store i64 4, ptr %t8
  br label %bb8
bb7:
  %t56 = load ptr, ptr %t2
  %t57 = getelementptr inbounds i8, ptr %t56, i64 8
  %t58 = load i64, ptr %t57
  %t59 = call {i64, i1} @llvm.umul.with.overflow.i64(i64 %t58, i64 2)
  %t60 = extractvalue {i64, i1} %t59, 0
  %t61 = extractvalue {i64, i1} %t59, 1
  %t62 = zext i1 %t61 to i8
  store i64 %t60, ptr %t10
  %t63 = getelementptr inbounds i8, ptr %t10, i64 8
  store i8 %t62, ptr %t63
  %t64 = getelementptr inbounds i8, ptr %t10, i64 8
  %t65 = load i8, ptr %t64
  %t66 = icmp eq i8 %t65, 0
  br i1 %t66, label %bb9, label %assert66fail, !prof !0
assert66fail:
  call void @tsr_panic_msg(ptr @.str.19, i64 33, ptr @.str.18, i64 19)
  unreachable
bb8:
  %t68 = load i64, ptr %t8
  %t69 = load i64, ptr %t4
  %t71 = icmp ult i64 %t68, %t69
  %t70 = zext i1 %t71 to i8
  store i8 %t70, ptr %t12
  %t72 = load i8, ptr %t12
  switch i8 %t72, label %bb10 [ i8 0, label %bb11 ]
bb9:
  %t73 = load i64, ptr %t10
  store i64 %t73, ptr %t8
  br label %bb8
bb10:
  %t74 = load i64, ptr %t4
  store i64 %t74, ptr %t8
  br label %bb12
bb11:
  br label %bb12
bb12:
  store i64 1, ptr %t14
  br label %bb13
bb13:
  %t75 = load i64, ptr %t14
  %t77 = icmp eq i64 %t75, 0
  %t76 = zext i1 %t77 to i8
  store i8 %t76, ptr %t16
  %t78 = load i8, ptr %t16
  switch i8 %t78, label %bb14 [ i8 0, label %bb15 ]
bb14:
  %t79 = load ptr, ptr %t2
  %t80 = getelementptr inbounds i8, ptr %t79, i64 8
  %t81 = load i64, ptr %t8
  store i64 %t81, ptr %t80
  ret void
bb15:
  br label %bb16
bb16:
  br label %bb18
bb17:
  br label %bb16
bb18:
  %t82 = load ptr, ptr %t2
  %t83 = getelementptr inbounds i8, ptr %t82, i64 8
  %t84 = load i64, ptr %t83
  %t86 = icmp eq i64 %t84, 0
  %t85 = zext i1 %t86 to i8
  store i8 %t85, ptr %t20
  %t87 = load i8, ptr %t20
  switch i8 %t87, label %bb19 [ i8 0, label %bb20 ]
bb19:
  %t88 = call ptr @"_Tstd.ptr.null_mut$d1045$h88588e221e814f18"()
  store ptr %t88, ptr %t19
  br label %bb22
bb20:
  %t89 = load ptr, ptr %t2
  %t90 = load ptr, ptr %t89
  store ptr %t90, ptr %t19
  br label %bb21
bb21:
  %t91 = load i64, ptr %t8
  %t92 = load i64, ptr %t14
  %t93 = call {i64, i1} @llvm.umul.with.overflow.i64(i64 %t91, i64 %t92)
  %t94 = extractvalue {i64, i1} %t93, 0
  %t95 = extractvalue {i64, i1} %t93, 1
  %t96 = zext i1 %t95 to i8
  store i64 %t94, ptr %t22
  %t97 = getelementptr inbounds i8, ptr %t22, i64 8
  store i8 %t96, ptr %t97
  %t98 = getelementptr inbounds i8, ptr %t22, i64 8
  %t99 = load i8, ptr %t98
  %t100 = icmp eq i8 %t99, 0
  br i1 %t100, label %bb23, label %assert100fail, !prof !0
assert100fail:
  call void @tsr_panic_msg(ptr @.str.19, i64 33, ptr @.str.20, i64 19)
  unreachable
bb22:
  br label %bb21
bb23:
  %t102 = load ptr, ptr %t19
  %t103 = load i64, ptr %t22
  %t104 = call ptr @realloc(ptr %t102, i64 %t103)
  store ptr %t104, ptr %t21
  br label %bb24
bb24:
  %t105 = load ptr, ptr %t21
  %t106 = call i8 @"_Tstd.ptr.*mut_T.is_null$d1041$h88588e221e814f18"(ptr %t105)
  store i8 %t106, ptr %t24
  br label %bb25
bb25:
  %t107 = load i8, ptr %t24
  switch i8 %t107, label %bb26 [ i8 0, label %bb27 ]
bb26:
  %t108 = load i64, ptr %t8
  %t109 = load i64, ptr %t14
  %t110 = call {i64, i1} @llvm.umul.with.overflow.i64(i64 %t108, i64 %t109)
  %t111 = extractvalue {i64, i1} %t110, 0
  %t112 = extractvalue {i64, i1} %t110, 1
  %t113 = zext i1 %t112 to i8
  store i64 %t111, ptr %t25
  %t114 = getelementptr inbounds i8, ptr %t25, i64 8
  store i8 %t113, ptr %t114
  %t115 = getelementptr inbounds i8, ptr %t25, i64 8
  %t116 = load i8, ptr %t115
  %t117 = icmp eq i8 %t116, 0
  br i1 %t117, label %bb29, label %assert117fail, !prof !0
assert117fail:
  call void @tsr_panic_msg(ptr @.str.19, i64 33, ptr @.str.21, i64 19)
  unreachable
bb27:
  br label %bb28
bb28:
  %t119 = load ptr, ptr %t21
  store ptr %t119, ptr %t27
  %t120 = load ptr, ptr %t2
  %t121 = load ptr, ptr %t27
  store ptr %t121, ptr %t120
  br label %bb31
bb29:
  %t122 = load i64, ptr %t25
  call void @tsr_alloc_failed(i64 %t122)
  unreachable
bb30:
  br label %bb28
bb31:
  %t123 = load ptr, ptr %t2
  %t124 = getelementptr inbounds i8, ptr %t123, i64 8
  %t125 = load i64, ptr %t8
  store i64 %t125, ptr %t124
  ret void
}

define internal void @"_Tstd.slice.__T.iter$d1095$hc0568d51bea3263f"(ptr noalias %ret, ptr %a1) unnamed_addr #0 {
entry:
  br label %bb0
bb0:
  call void @llvm.memcpy.p0.p0.i64(ptr %ret, ptr %a1, i64 16, i1 false)
  %t1 = getelementptr inbounds i8, ptr %ret, i64 16
  store i64 0, ptr %t1
  ret void
}

define internal ptr @"_Tstd.slice.Iter_'0__T_.next$d1121$hc41eecf9157d39fc"(ptr noalias nonnull dereferenceable(24) %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  %t4 = alloca [1 x i8], align 1
  %t5 = alloca [8 x i8], align 8
  %t6 = alloca [1 x i8], align 1
  %t7 = alloca [16 x i8], align 8
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [8 x i8], align 8
  %t10 = alloca [1 x i8], align 1
  %t11 = alloca [8 x i8], align 8
  %t13 = alloca [16 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  %t12 = load ptr, ptr %t2
  call void @llvm.memcpy.p0.p0.i64(ptr %t13, ptr %t12, i64 16, i1 false)
  %t14 = call i64 @"_Tstd.slice.__T.len$d1089$hc0568d51bea3263f"(ptr %t13)
  store i64 %t14, ptr %t3
  br label %bb1
bb1:
  %t15 = load ptr, ptr %t2
  %t16 = getelementptr inbounds i8, ptr %t15, i64 16
  %t17 = load i64, ptr %t16
  %t18 = load i64, ptr %t3
  %t20 = icmp ult i64 %t17, %t18
  %t19 = zext i1 %t20 to i8
  store i8 %t19, ptr %t4
  %t21 = load i8, ptr %t4
  switch i8 %t21, label %bb2 [ i8 0, label %bb3 ]
bb2:
  %t22 = load ptr, ptr %t2
  %t23 = getelementptr inbounds i8, ptr %t22, i64 16
  %t24 = load i64, ptr %t23
  store i64 %t24, ptr %t5
  %t25 = load ptr, ptr %t2
  %t26 = getelementptr inbounds i8, ptr %t25, i64 16
  %t27 = load i64, ptr %t26
  %t28 = call {i64, i1} @llvm.uadd.with.overflow.i64(i64 %t27, i64 1)
  %t29 = extractvalue {i64, i1} %t28, 0
  %t30 = extractvalue {i64, i1} %t28, 1
  %t31 = zext i1 %t30 to i8
  store i64 %t29, ptr %t7
  %t32 = getelementptr inbounds i8, ptr %t7, i64 8
  store i8 %t31, ptr %t32
  %t33 = getelementptr inbounds i8, ptr %t7, i64 8
  %t34 = load i8, ptr %t33
  %t35 = icmp eq i8 %t34, 0
  br i1 %t35, label %bb5, label %assert35fail, !prof !0
assert35fail:
  call void @tsr_panic_msg(ptr @.str.4, i64 28, ptr @.str.22, i64 22)
  unreachable
bb3:
  store ptr null, ptr %t1
  br label %bb4
bb4:
  %t37 = load ptr, ptr %t1
  ret ptr %t37
bb5:
  %t38 = load ptr, ptr %t2
  %t39 = getelementptr inbounds i8, ptr %t38, i64 16
  %t40 = load i64, ptr %t7
  store i64 %t40, ptr %t39
  %t41 = load i64, ptr %t5
  store i64 %t41, ptr %t8
  %t42 = load ptr, ptr %t2
  %t43 = load ptr, ptr %t42
  %t44 = getelementptr inbounds i8, ptr %t42, i64 8
  %t45 = load i64, ptr %t44
  store i64 %t45, ptr %t9
  %t46 = load i64, ptr %t8
  %t47 = load i64, ptr %t9
  %t49 = icmp ult i64 %t46, %t47
  %t48 = zext i1 %t49 to i8
  store i8 %t48, ptr %t10
  %t50 = load i8, ptr %t10
  %t51 = icmp ne i8 %t50, 0
  br i1 %t51, label %bb6, label %assert51fail, !prof !0
assert51fail:
  %t53 = load i64, ptr %t9
  %t54 = load i64, ptr %t8
  call void @tsr_panic_bounds(i64 %t54, i64 %t53, ptr @.str.23, i64 22)
  unreachable
bb6:
  %t55 = load ptr, ptr %t2
  %t56 = load ptr, ptr %t55
  %t57 = getelementptr inbounds i8, ptr %t55, i64 8
  %t58 = load i64, ptr %t57
  %t59 = load i64, ptr %t8
  %t60 = mul i64 %t59, 1
  %t61 = getelementptr inbounds i8, ptr %t56, i64 %t60
  store ptr %t61, ptr %t11
  %t62 = load ptr, ptr %t11
  store ptr %t62, ptr %t1
  br label %bb4
}

define internal i8 @"_Tstd.prim.u8.clone$d732$h4d8e9eb8ebb1c1c6"(ptr nonnull dereferenceable(1) %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  %t3 = load ptr, ptr %t2
  %t4 = load i8, ptr %t3
  store i8 %t4, ptr %t1
  %t5 = load i8, ptr %t1
  ret i8 %t5
}

define internal void @"_Tstd.vec.Vec_T_.push$d1251$hc0568d51bea3263f"(ptr noalias nonnull dereferenceable(24) %a1, i8 %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [1 x i8], align 1
  %t5 = alloca [1 x i8], align 1
  %t6 = alloca [8 x i8], align 8
  %t7 = alloca [1 x i8], align 1
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [1 x i8], align 1
  %t10 = alloca [16 x i8], align 8
  store ptr %a1, ptr %t2
  store i8 %a2, ptr %t3
  br label %bb0
bb0:
  %t11 = load ptr, ptr %t2
  %t12 = getelementptr inbounds i8, ptr %t11, i64 16
  %t13 = load i64, ptr %t12
  %t14 = load ptr, ptr %t2
  %t15 = getelementptr inbounds i8, ptr %t14, i64 8
  %t16 = load i64, ptr %t15
  %t18 = icmp eq i64 %t13, %t16
  %t17 = zext i1 %t18 to i8
  store i8 %t17, ptr %t5
  %t19 = load i8, ptr %t5
  switch i8 %t19, label %bb1 [ i8 0, label %bb2 ]
bb1:
  %t20 = load ptr, ptr %t2
  store ptr %t20, ptr %t6
  %t21 = load ptr, ptr %t6
  call void @"_Tstd.vec.Vec_T_.reserve$d1250$hc0568d51bea3263f"(ptr %t21, i64 1)
  br label %bb4
bb2:
  br label %bb3
bb3:
  br label %bb6
bb4:
  br label %bb5
bb5:
  br label %bb3
bb6:
  %t22 = load ptr, ptr %t2
  %t23 = load ptr, ptr %t22
  %t24 = load ptr, ptr %t2
  %t25 = getelementptr inbounds i8, ptr %t24, i64 16
  %t26 = load i64, ptr %t25
  %t27 = call ptr @"_Tstd.ptr.*mut_T.add$d1040$h88588e221e814f18"(ptr %t23, i64 %t26)
  store ptr %t27, ptr %t8
  br label %bb7
bb7:
  %t28 = load ptr, ptr %t8
  %t29 = load i8, ptr %t3
  store i8 %t29, ptr %t28
  br label %bb8
bb8:
  br label %bb9
bb9:
  %t30 = load ptr, ptr %t2
  %t31 = getelementptr inbounds i8, ptr %t30, i64 16
  %t32 = load i64, ptr %t31
  %t33 = call {i64, i1} @llvm.uadd.with.overflow.i64(i64 %t32, i64 1)
  %t34 = extractvalue {i64, i1} %t33, 0
  %t35 = extractvalue {i64, i1} %t33, 1
  %t36 = zext i1 %t35 to i8
  store i64 %t34, ptr %t10
  %t37 = getelementptr inbounds i8, ptr %t10, i64 8
  store i8 %t36, ptr %t37
  %t38 = getelementptr inbounds i8, ptr %t10, i64 8
  %t39 = load i8, ptr %t38
  %t40 = icmp eq i8 %t39, 0
  br i1 %t40, label %bb10, label %assert40fail, !prof !0
assert40fail:
  call void @tsr_panic_msg(ptr @.str.4, i64 28, ptr @.str.24, i64 18)
  unreachable
bb10:
  %t42 = load ptr, ptr %t2
  %t43 = getelementptr inbounds i8, ptr %t42, i64 16
  %t44 = load i64, ptr %t10
  store i64 %t44, ptr %t43
  br label %bb11
bb11:
  ret void
}

define internal void @"_Tstd.fmt.Formatter.as_str$d132$h4d8e9eb8ebb1c1c6"(ptr noalias %ret, ptr nonnull dereferenceable(24) %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  %t2 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t1
  br label %bb0
bb0:
  %t3 = load ptr, ptr %t1
  store ptr %t3, ptr %t2
  %t4 = load ptr, ptr %t2
  call void @"_Tstd.string.String.as_str$d1187$h4d8e9eb8ebb1c1c6"(ptr %ret, ptr %t4)
  br label %bb1
bb1:
  ret void
}

define internal void @"_Tstd.panic.panic_impl$d465$h650867cc8aff8c35"(ptr %a1, ptr %a2) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [1 x i8], align 1
  %t3 = alloca [1 x i8], align 1
  %t4 = alloca [32 x i8], align 8
  %t5 = alloca [8 x i8], align 8
  %t6 = alloca [1 x i8], align 1
  %t7 = alloca [1 x i8], align 1
  %t8 = alloca [8 x i8], align 8
  %t9 = alloca [8 x i8], align 8
  %t10 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  br label %bb1
bb1:
  %t11 = call i8 @tsr_begin_panic()
  store i8 %t11, ptr %t3
  br label %bb2
bb2:
  %t12 = load i8, ptr %t3
  switch i8 %t12, label %bb3 [ i8 0, label %bb4 ]
bb3:
  call void @tsr_abort()
  unreachable
bb4:
  br label %bb5
bb5:
  call void @llvm.memcpy.p0.p0.i64(ptr %t4, ptr %a1, i64 16, i1 false)
  %t13 = getelementptr inbounds i8, ptr %t4, i64 16
  call void @llvm.memcpy.p0.p0.i64(ptr %t13, ptr %a2, i64 16, i1 false)
  %t14 = call ptr @tsr_get_hook()
  store ptr %t14, ptr %t5
  br label %bb7
bb6:
  br label %bb5
bb7:
  %t15 = load ptr, ptr %t5
  %t16 = call i8 @"_Tstd.ptr.*const_T.is_null$d1037$h88588e221e814f18"(ptr %t15)
  store i8 %t16, ptr %t7
  br label %bb8
bb8:
  %t17 = load i8, ptr %t7
  switch i8 %t17, label %bb9 [ i8 0, label %bb10 ]
bb9:
  store ptr %t4, ptr %t8
  %t18 = load ptr, ptr %t8
  call void @"_Tstd.panic.default_hook$d464$h650867cc8aff8c35"(ptr %t18)
  br label %bb12
bb10:
  %t19 = load ptr, ptr %t5
  store ptr %t19, ptr %t9
  br label %bb13
bb11:
  call void @tsr_abort()
  unreachable
bb12:
  br label %bb11
bb13:
  store ptr %t4, ptr %t10
  %t20 = load ptr, ptr %t9
  %t21 = load ptr, ptr %t10
  call void %t20(ptr %t21)
  br label %bb14
bb14:
  br label %bb11
bb15:
  br label %bb16
bb16:
  ret void
}

define internal ptr @"_Tstd.ptr.null_mut$d1045$h88588e221e814f18"() unnamed_addr #0 {
entry:
  %t1 = alloca [8 x i8], align 8
  br label %bb0
bb0:
  %t2 = inttoptr i64 0 to ptr
  store ptr %t2, ptr %t1
  %t3 = load ptr, ptr %t1
  ret ptr %t3
}

define internal i8 @"_Tstd.ptr.*mut_T.is_null$d1041$h88588e221e814f18"(ptr %a1) unnamed_addr #0 {
entry:
  %t1 = alloca [1 x i8], align 1
  %t2 = alloca [8 x i8], align 8
  %t3 = alloca [8 x i8], align 8
  store ptr %a1, ptr %t2
  br label %bb0
bb0:
  %t4 = load ptr, ptr %t2
  %t5 = ptrtoint ptr %t4 to i64
  store i64 %t5, ptr %t3
  %t6 = load i64, ptr %t3
  %t8 = icmp eq i64 %t6, 0
  %t7 = zext i1 %t8 to i8
  store i8 %t7, ptr %t1
  %t9 = load i8, ptr %t1
  ret i8 %t9
}

define internal void @"_Tdrop$hccb0982392bb9412"(ptr %p) unnamed_addr #0 {
entry:
  %g1 = getelementptr inbounds i8, ptr %p, i64 0
  call void @"_Tdrop$h70a4a87245269e83"(ptr %g1)
  ret void
}

define internal void @"_Tdrop$h70a4a87245269e83"(ptr %p) unnamed_addr #0 {
entry:
  %g1 = getelementptr inbounds i8, ptr %p, i64 0
  call void @"_Tdrop$h42dfd2915903dd17"(ptr %g1)
  ret void
}

define internal void @"_Tdrop$h42dfd2915903dd17"(ptr %p) unnamed_addr #0 {
entry:
  call void @"_Tstd.vec.Vec_T_.drop$d1274$hc0568d51bea3263f"(ptr %p)
  ret void
}

define i32 @tsr_main() #0 {
entry:
  call void @"_Tfib.main$d1310$h9612b07b5ecb5a5"()
  ret i32 0
}

define void @tsr_rt_panic(ptr %m, i64 %ml, ptr %l, i64 %ll) #0 {
entry:
  %a = alloca [16 x i8], align 8
  %b = alloca [16 x i8], align 8
  store ptr %m, ptr %a
  %a1 = getelementptr inbounds i8, ptr %a, i64 8
  store i64 %ml, ptr %a1
  store ptr %l, ptr %b
  %b1 = getelementptr inbounds i8, ptr %b, i64 8
  store i64 %ll, ptr %b1
  call void @"_Tstd.panic.panic_impl$d465$h9612b07b5ecb5a5"(ptr %a, ptr %b)
  unreachable
}

!0 = !{!"branch_weights", i32 2000, i32 1}

attributes #0 = { nounwind }
