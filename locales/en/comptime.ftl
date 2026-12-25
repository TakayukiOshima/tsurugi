comptime-array-len = array length must be a compile-time constant (an integer literal, a `const`, a `comptime` parameter, or an associated constant `T.N` of a trait bound)
comptime-runtime-local = the local variable `{ $name }` is a run-time value and cannot be used inside `comptime`
comptime-io = `{ $name }` performs I/O and cannot run at compile time
comptime-unsafe = `unsafe` code cannot run at compile time
comptime-return = `return` is not allowed inside a `comptime` block
