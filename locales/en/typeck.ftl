typeck-mismatch = mismatched types: expected `{ $expected }`, found `{ $found }`
    .label = expected `{ $expected }`
typeck-hole-in-signature = the placeholder `_` is not allowed in item signatures; write the type explicitly
typeck-wrong-generic-count = wrong number of generic arguments for `{ $name }`: expected { $expected }, found { $found }
typeck-no-generics = type `{ $name }` does not take generic arguments
typeck-expected-type-arg = expected a type argument
typeck-trait-as-type = trait `{ $name }` cannot be used as a type
    .fix = use `dyn { $name }` for dynamic dispatch, or a generic parameter with a `{ $name }` bound
typeck-not-a-trait = `{ $name }` is not a trait
typeck-unknown-assoc-type = cannot find associated type `{ $name }` for `{ $ty }`
typeck-fn-without-body = function without a body
typeck-inherent-impl-foreign = cannot define inherent methods for `{ $ty }` outside the package that defines it
typeck-orphan-impl = `impl { $trait } for { $ty }` is not allowed here
    .note = a trait can only be implemented in the package that defines either the trait or the type (coherence rule)
typeck-missing-trait-item = missing `{ $name }` in implementation of trait `{ $trait }`
typeck-not-member-of-trait = `{ $name }` is not a member of trait `{ $trait }`
typeck-impl-sig-mismatch = method `{ $name }` has a signature incompatible with the trait
    .trait = the trait declares it here
typeck-type-annotations-needed = type annotations needed: cannot infer the type here
typeck-trait-not-impl = the trait `{ $trait }` is not implemented for `{ $ty }`
    .derive = add `@derive({ $trait })` to the type definition
typeck-const-needs-type = constant `{ $name }` needs a type annotation to be used here
typeck-struct-variant-as-value = `{ $name }` has named fields; construct it with `{ $name } {"{"} ... {"}"}`
typeck-no-assoc-fn = no function or constant named `{ $name }` for type `{ $ty }`
    .label = not found
typeck-not-callable = `{ $ty }` is not a function and cannot be called
typeck-arg-count = `{ $name }` takes { $expected } argument(s) but { $found } were given
typeck-no-method = no method named `{ $name }` found for `{ $ty }`
    .label = method not found
    .is-field = `{ $name }` is a field; remove the parentheses to read it
typeck-method-ambiguous = multiple applicable methods named `{ $name }` for `{ $ty }`: `{ $a }` and `{ $b }`
    .label = ambiguous method call
    .note = call it through the trait to choose one, e.g. `{ $a }.{ $name }(&x)` or `{ $b }.{ $name }(&x)`
typeck-no-field = no field `{ $name }` on type `{ $ty }`
    .label = unknown field
typeck-cannot-index = cannot index `{ $ty }` with `{ $idx }`
    .str = strings are indexed by byte ranges (`&s[a..b]`); to get a character use `s.chars().nth(i)`, and for a byte use `s.as_bytes()[i]`
    .comptime = a comptime argument must be known at compile time: an integer, `bool` or `char` literal, a `const`, a comptime parameter, or an expression of these (`f[N * 2]()`); a run-time value such as a local variable cannot be used
typeck-bad-index = expected a single index expression
typeck-invalid-assign-lhs = invalid left-hand side of assignment
typeck-binop-unsupported = operator `{ $op }` cannot be applied to type `{ $ty }`
typeck-unop-unsupported = operator `{ $op }` cannot be applied to type `{ $ty }`
typeck-neg-unsigned = cannot negate a value of unsigned type `{ $ty }`
typeck-break-outside-loop = `break`/`continue` outside of a loop
typeck-break-value-in-while = `break` with a value is only allowed inside `loop`
typeck-unused-result = unused `Result` value
    .label = this `Result` may be an error that must be handled
    .fix = handle the error with `?` or `match`, or discard it explicitly with `let _ =`
typeck-field-twice = field `{ $name }` specified more than once
typeck-missing-fields = missing field(s) { $fields } in initializer of `{ $ty }`
typeck-not-iterable = `{ $ty }` is not an iterator and does not implement `IntoIterator`
typeck-try-convert = `?` cannot convert error type `{ $from }` into `{ $to }`
typeck-try-convert.note = write `impl From[{ $from }] for { $to }`; if the function returns `std.error.Error`, implementing `Display` for `{ $from }` is enough (§9.2)
    .note = implement `From[{ $from }] for { $to }` to enable automatic conversion
typeck-try-wrong-return = `?` can only be used in a function returning `Result` or `Option` (this returns `{ $ty }`)
typeck-try-on-non-result = `?` cannot be applied to type `{ $ty }`
typeck-await-outside-async = `.await` can only be used inside an `async fn` or an `async { … }` block
typeck-fmt-not-literal = the first argument must be a format string literal
typeck-fmt-invalid = invalid format string: { $detail }
typeck-fmt-arg-count = format string has { $holes } placeholder(s) but { $args } argument(s) were given
typeck-fmt-arg-index = invalid reference to argument { $index } (there are { $args } argument(s); positions start at 0)
typeck-fmt-arg-unused = argument { $index } is never used in the format string
typeck-named-arg = named arguments (`name = value`) are only allowed in format builtins such as `println` and `format`
typeck-derive-bad-item = `@derive` can only be applied to structs and enums
typeck-derive-unknown = cannot derive `{ $name }` (supported: { $list })
typeck-int-lit-range = literal `{ $value }` out of range for `{ $ty }` ({ $min }..={ $max })
typeck-bad-cast = cannot cast `{ $from }` as `{ $to }`
typeck-repeat-not-copy = array repeat expression requires `{ $ty }` to be `Copy`
typeck-or-pattern-binding = variable `{ $name }` is not bound in all alternatives of this pattern
typeck-pattern-arity = this pattern has { $found } field(s), but the type has { $expected }
typeck-pattern-needs-fields = `{ $name }` does not match the form of this pattern
typeck-pattern-missing-fields = pattern does not mention field(s) { $fields } of `{ $ty }`
    .fix = add `..` to ignore the remaining fields
typeck-range-pattern-type = range patterns are only allowed for integers and `char`, not `{ $ty }`
typeck-float-pattern = floating point literals cannot be used in patterns
typeck-not-a-pattern = `{ $name }` cannot be used as a pattern
typeck-refutable-let = refutable pattern in `let`: `{ $pat }` not covered
    .note = use `match` to handle the other cases
typeck-non-exhaustive = non-exhaustive patterns: `{ $pat }` not covered
    .label = pattern `{ $pat }` not covered
    .fix = add a match arm for `{ $pat }`
typeck-unreachable-arm = unreachable pattern: earlier arms already cover every value
typeck-no-trait-method = trait `{ $trait }` has no method `{ $name }`
unsafe-call-requires-unsafe = call to unsafe function `{ $name }` requires an `unsafe` block
    .fix = wrap the operation in `unsafe { ... }` after checking the documented safety conditions
unsafe-deref-raw = dereference of a raw pointer requires an `unsafe` block
typeck-overlapping-impls = conflicting implementations of trait `{ $trait }` for type `{ $ty }`
    .first = first implementation here
    .specialize = one implementation is more specific than the other; mark the methods of the general one that may be overridden as `default fn` to make this a specialization (§8.6.1)
typeck-specialize-non-default = `{ $name }` is not `default` in the parent implementation, so a specializing implementation cannot override it (trait `{ $trait }`)
    .note = write `default fn { $name }` in the more general implementation to let more specific implementations override it (§8.6.1)
    .parent = the parent implementation's `{ $name }` is here
typeck-specialize-assoc-item = a specializing implementation cannot define the associated type or constant `{ $name }` (it is inherited from the parent implementation)
typeck-specialize-lifetime = a specializing implementation must not be selected by lifetimes
    .note = `'static`, a repeated lifetime or a lifetime bound in the implemented type cannot be told apart after monomorphization erases lifetimes (§8.6.1)
typeck-default-outside-impl = `default fn` is only allowed inside a trait implementation
typeck-closure-to-fn-ptr = a closure that captures `{ $name }` cannot be converted to a function pointer
    .note = function pointers carry no environment; make the parameter generic instead (for example `F: Fn(i32) -> i32`)
typeck-call-fnmut-through-shared = cannot call a `FnMut` closure through a shared reference
    .note = the closure modifies the variables it captures; call it through `&mut` instead
typeck-call-fnonce-through-ref = cannot call a `FnOnce` closure through a reference
    .note = the closure consumes the variables it captures and must be called by value
typeck-fn-trait-impl = the traits `Fn`, `FnMut` and `FnOnce` cannot be implemented manually
typeck-closure-kind-fnmut = this closure is only `FnMut` because it modifies the captured variable `{ $name }`
typeck-closure-kind-fnonce = this closure is only `FnOnce` because it moves the captured variable `{ $name }` out of the closure
unsafe-static-mut = access to `static mut` `{ $name }` requires an `unsafe` block (it may be modified through other paths)
    .fix = check why the access is exclusive, then wrap it in `unsafe { ... }`
typeck-static-in-const = static `{ $name }` cannot be used during compile-time evaluation (const, comptime or a static initializer)
unsafe-asm = inline assembly `asm(...)` requires an `unsafe` block
typeck-asm-operand-type = `asm` operands must be integers, bool or raw pointers (found `{ $ty }`)
typeck-core-heap-use = `{ $name }` ({ $module }) uses the heap or the operating system and is not available in a `std = "core"` package (LR-07)
typeck-core-no-panic-handler = a `std = "core"` executable needs a panic handler (`@panic_handler fn(msg: &str, loc: &str) -> !`)
typeck-alloc-os-use = `{ $name }` ({ $module }) uses the operating system and is not available in a `std = "alloc"` package (§12.2)
typeck-let-else-not-diverging = the `else` block of `let ... else` must not finish normally
    .note = end the block with `return`, `break`, `continue` or a call that never returns such as `panic(...)`
typeck-irrefutable-let = irrefutable pattern in `if let`, `while let` or `let ... else`
    .note = this pattern always matches, so the `else` branch is never taken; use a plain `let` (or `loop`) instead
typeck-deref-mut-missing = cannot modify the value behind `{ $ty }`: it implements `Deref` but not `DerefMut`
    .note = through `Deref` alone the contents can only be read (for example `Rc` gives shared ownership); use a type that implements `DerefMut` such as `Box`, or a method that returns `&mut`
typeck-binding-not-allowed = associated type binding `{ $name } = …` is only allowed in a trait bound
typeck-duplicate-binding = associated type `{ $name }` is bound more than once
typeck-assoc-binding-mismatch = `{ $assoc }` of `{ $ty }` is `{ $found }`, but the bound requires `{ $expected }`
typeck-dyn-multiple = `dyn` with more than one trait other than `Send` and `Share` is not supported here (the traits must be named so that they resolve where the type is written, and `Fn` traits cannot be combined)
typeck-dyn-duplicate = the same trait appears twice in this `dyn` type
typeck-dyn-lifetime = a trait object can have only one lifetime bound
typeck-not-object-safe = the trait `{ $trait }` cannot be made into an object (`dyn { $trait }`)
typeck-not-object-safe.assoc-type = it has the associated type `{ $name }`
typeck-not-object-safe.assoc-const = it has the associated constant `{ $name }`
typeck-not-object-safe.no-self = the method `{ $name }` has no `self` receiver; trait objects need `&self` or `&mut self`
typeck-not-object-safe.self-by-value = the method `{ $name }` takes `self` by value; trait objects need `&self` or `&mut self`
typeck-not-object-safe.generic = the method `{ $name }` has type parameters
typeck-not-object-safe.uses-self = the method `{ $name }` uses `Self` in its parameters or return type
typeck-not-object-safe.impl-trait = the method `{ $name }` returns `impl Trait`, whose hidden type differs for each implementation
typeck-dyn-missing-assoc = the value of the associated type { $names } must be specified in `dyn { $trait }`
typeck-dyn-missing-assoc.help = specify every associated type, as in `dyn { $trait }[{ $hint }]`
typeck-dyn-method-unavailable = the method `{ $name }` cannot be called on the trait object `{ $ty }`
typeck-dyn-method-unavailable.note = the method is not in the vtable (§8.10.3), so call it on a value of a concrete type
typeck-not-object-safe.assoc-type-generic = it has the generic associated type `{ $name }`
typeck-unsafe-impl-safe-trait = the trait `{ $trait }` is not unsafe; remove `unsafe` from this impl
typeck-safe-impl-unsafe-trait = the trait `{ $trait }` is unsafe to implement; write `unsafe impl` and state why it is sound in a `// SAFETY:` comment
typeck-unsafe-inherent-impl = an inherent impl cannot be `unsafe`
typeck-static-not-share = the type `{ $ty }` of a `static` must implement `Share`, because a `static` can be used from several threads at once
    .help = use a type that synchronizes access (such as `std.sync.Mutex` or the atomic types), or `static mut` and `unsafe` code
typeck-closure-capture-not-auto = the closure captures `{ $name }` of type `{ $capty }`, which does not implement `{ $trait }`
typeck-slice-pattern-type = slice patterns can only match arrays and slices, not `{ $ty }`
typeck-slice-pattern-len = this pattern has { $found } element(s), but the array has { $expected }
typeck-slice-pattern-len-min = this pattern needs at least { $found } element(s), but the array has { $expected }
typeck-slice-rest-unsized = the rest of a slice (`[]T`) cannot be bound by value; match through a reference to bind it as `&[]T`
typeck-slice-pattern-generic-len = the length of the array (`{ $ty }`) must be known before it is matched with a slice pattern; add a type annotation
typeck-array-len-mismatch = mismatched array lengths: expected `{ $expected }`, found `{ $found }`
typeck-unconstrained-comptime-param = comptime parameter(s) { $name } are not determined by the implemented type `{ $ty }`
    .note = each comptime parameter must appear in the type on its own (`[N]T`), in a linear length expression (`[N + 1]T`, `[2 * N]T`), or in a polynomial of that parameter alone (`[N * N]T`)
typeck-len-param-unknown = cannot infer the value of comptime parameter(s) { $names }
    .note = the array lengths must satisfy `{ $eq }`, which does not determine it
    .help = specify the comptime arguments explicitly, as in `{ $owner }[…]`
typeck-len-no-solution = no value of comptime parameter(s) { $names } satisfies `{ $eq }`
typeck-len-declared-here = the expected length is declared here
typeck-async-many-lifetimes = an `async fn` that borrows can use at most one named lifetime; the returned `std.task.Borrowed` lives as long as all the borrowed arguments, so give them the same lifetime or leave it out
typeck-async-not-send-across-await = `{ $name }` (type `{ $ty }`) is not `Send` but is alive across an `.await`; the Future must be `Send`, so drop it before the `.await` or use a `Send` type such as `Arc[T]`
typeck-global-allocator-not-static = `@global_allocator` can only be put on a `static` item
typeck-global-allocator-multiple = only one `@global_allocator` may be defined in a program
typeck-global-allocator-trait = the type `{ $ty }` of the `@global_allocator` static does not implement `{ $trait }`; a global allocator must implement `std.alloc.Allocator` and `Share`
typeck-property-bad-item = `@property` can only be put on a function
typeck-property-bad-signature = the property `{ $name }` must be a non-generic, non-async function with 1 to 4 parameters whose types implement `std.testing.Arbitrary`
typeck-unused-must-use-fn = unused return value of `{ $name }` that must be used
typeck-unused-must-use-ty = unused value of type `{ $ty }` that must be used
typeck-unused-must-use-reason = { $reason }
typeck-unused-must-use-fix = use the value, or discard it explicitly with `let _ =`

# impl Trait（§8.13）
typeck-impl-trait-position = `impl Trait` is only allowed in the parameter and return types of functions and inherent methods, and in the return types of trait methods
typeck-impl-trait-position.note = use a generic parameter (`[T: Trait]`) or a trait object (`Box[dyn Trait]`) instead
typeck-impl-trait-no-trait = `impl` needs at least one trait
typeck-opaque-recursive = cannot infer the type hidden behind `impl Trait`: the function returns the result of calling itself
typeck-opaque-recursive.note = return a concrete value on every path, or use `Box[dyn Trait]` for a recursive result
typeck-opaque-unknown = cannot infer the type hidden behind `impl Trait` from the function body
typeck-opaque-distinct = each `impl Trait` in a return type is a distinct type, even if the bounds are the same

# トレイトの関連定数（§8.4.1）
typeck-impl-const-ty-mismatch = the type of the associated constant `{ $name }` differs from the trait: expected `{ $expected }`, found `{ $found }`

# 浮動小数点数の順序（§4.3）
typeck-float-not-ord = floating-point numbers are not totally ordered because of NaN; compare with `total_cmp` (e.g. `v.sort_by(|a, b| a.total_cmp(b))`) or `partial_cmp`

# 演算子のトレイト・型引数の既定値（§8.7、§8.1）
typeck-binop-unsupported.rhs = the right-hand side has type `{ $rhs }`; implement the operator trait with that type as `Rhs` (e.g. `impl { $trait }[{ $rhs }] for { $ty }`)
typeck-param-default-here = type parameter defaults can only be given in trait, struct, enum and type alias declarations
typeck-param-default-order = the type parameter `{ $name }` without a default must come before the parameters with defaults

# ラベル付きブロック（§5.6.1）
typeck-unlabeled-in-labeled-block = an unlabeled `{ $kw }` cannot be used directly inside a labeled block; write the label of the loop or block it leaves
typeck-continue-labeled-block = `continue '{ $name }` cannot target a labeled block; only loops can be continued

# 関連型の境界（§8.4）
typeck-assoc-bound-unmet = the associated type `{ $name }` = `{ $ty }` does not implement `{ $bound }`, which the trait requires
typeck-assoc-bound-proj = the associated type `{ $name }` does not satisfy the trait's bound: its `{ $assoc }` must be `{ $expected }`, found `{ $found }`
typeck-assoc-generic-count = the associated type `{ $name }` takes { $expected } generic argument(s), but { $found } were given
    .note = lifetime arguments may be omitted, but type and constant arguments must all be written (`Self.Member[T]`)
typeck-impl-assoc-generics = the associated type `{ $name }` must have the same generic parameters as in the trait: the trait declares { $elt } lifetime and { $ety } type/constant parameter(s), the implementation { $flt } and { $fty }
unsafe-union-read = reading the union field `{ $name }` requires an `unsafe` block (the compiler does not know which field holds a value)
typeck-union-lit-fields = a union literal must initialize exactly one field, found { $found }
typeck-union-pattern = a union cannot be destructured with a pattern; read a field in an `unsafe` block instead
typeck-union-field-drop = the union field `{ $name }` has type `{ $ty }`, which is not `Copy`; a union never drops its fields
    .note = wrap the field type in `std.mem.ManuallyDrop[...]` and drop the value yourself
typeck-union-drop-impl = a union cannot implement `Drop` (`{ $ty }`)
typeck-derive-union = `{ $name }` cannot be derived for a union; only `Copy` and `Clone` can
typeck-discr-with-fields = the enum `{ $name }` cannot give explicit discriminants because its variant `{ $variant }` has fields
    .label = this variant has fields
typeck-discr-not-const = a discriminant must be an integer constant expression (integer literals, `-`, `!`, arithmetic and bit operators, parentheses)
    .note = names of constants cannot be used here; the value must also fit in `i64`
typeck-discr-overflow = the discriminant of `{ $variant }` (the previous value + 1) does not fit in `i64`
typeck-discr-duplicate = the discriminant `{ $value }` of `{ $b }` is already used by `{ $a }`
    .previous = `{ $a }` has this value
typeck-discr-repr-c = the discriminant `{ $value }` of `{ $variant }` does not fit in a C `int`, which `@repr(C)` enums use
typeck-rpitit-bound = the return type `{ $ty }` of `{ $name }` does not satisfy the bounds of the trait's `impl Trait`
    .trait = the trait method's return type requires these bounds
