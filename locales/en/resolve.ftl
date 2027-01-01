resolve-duplicate = the name `{ $name }` is defined multiple times
    .previous = previous definition of `{ $name }` here
resolve-bad-trait-item = only functions, associated types and associated constants can appear in a trait
resolve-bad-impl-item = only functions, associated types and constants can appear in an impl
resolve-unresolved-import = unresolved import `{ $path }`
    .label = `{ $name }` not found
resolve-did-you-mean = a similar name exists: `{ $suggestion }`
resolve-import-cycle = circular import between modules: { $cycle }
    .note = modules must form a tree of dependencies so they can be compiled in parallel; move the shared items to a separate module
resolve-unknown-type = cannot find type `{ $name }` in this scope
    .label = not found in this scope
resolve-self-outside-impl = `Self` can only be used inside an `impl` or `trait`
resolve-bad-path = invalid path
resolve-not-a-type = `{ $name }` is not a type
resolve-unknown-trait = cannot find trait `{ $name }` in this scope
resolve-not-found-in-module = cannot find `{ $name }` in module `{ $module }`
resolve-unknown-path = cannot find `{ $name }` in this scope
    .label = not found
resolve-unknown-name = cannot find value `{ $name }` in this scope
    .label = not found in this scope
resolve-self-value = `self` is only available in methods with a `self` parameter
resolve-not-a-struct = expected a struct or a struct-like enum variant
resolve-type-as-value = expected a value, found type `{ $name }`
resolve-module-as-value = expected a value, found module `{ $name }`
resolve-trait-as-value = expected a value, found trait `{ $name }`
resolve-private = `{ $name }` is private
    .package = it is declared `pub(package)`, so it can only be used inside its own package
resolve-private-field = field `{ $name }` of `{ $ty }` is private
    .package = it is declared `pub(package)`, so it can only be used inside its own package
internal-missing-lang = internal error: the standard library does not define `{ $name }`
driver-cannot-read = cannot read `{ $path }`
resolve-undeclared-label = use of undeclared label `{ $name }`
    .note = labels name an enclosing `loop`, `while` or `for` (for example `'outer: loop { ... break 'outer }`); a closure cannot refer to labels outside it
resolve-cfg-key = unknown `@cfg` key `{ $name }` (expected `os`, `arch` or `family`)
resolve-cfg-value = the value in `@cfg` must be a string, as in `os = "windows"`
resolve-cfg-predicate = unknown `@cfg` predicate `{ $name }` (expected `unix`, `windows`, `test`, `debug_assertions`, `key = "value"`, `not`, `all` or `any`)
resolve-cfg-not = `not` in `@cfg` takes exactly one predicate
resolve-cfg-operator = unknown `@cfg` operator `{ $name }` (expected `not`, `all` or `any`)
resolve-cfg-expected = expected a `@cfg` predicate such as `os = "windows"`
resolve-cfg-arity = `@cfg` takes exactly one predicate; combine several with `all(…)` or `any(…)`
resolve-unknown-attr = unknown attribute `@{ $name }`; it is ignored

# トレイトの関連定数（§8.4.1）
resolve-const-without-value = the constant `{ $name }` needs a value; only a constant declared in a trait may omit it
