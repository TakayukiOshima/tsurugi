driver-no-manifest = could not find `Tsurugi.toml` in this directory or any parent; run `tsr new <name>` or pass a `.tsr` file
driver-no-main = no `main` function found in the package root
driver-created = created package `{ $name }` at { $path }
driver-already-project = `{ $path }` already contains a Tsurugi.toml
driver-added = added dependency: { $dep }
driver-built = built { $path }
driver-updated = dependencies resolved; Tsurugi.lock is up to date
driver-running-tests = running { $count } test(s)
driver-test-result = test result: { $result }. { $passed } passed; { $failed } failed; finished in { $time }
driver-lint-summary = lint finished: { $errors } error(s), { $warnings } warning(s)
driver-no-explain = no explanation is available for `{ $code }`
driver-login = signing key ready. public key: { $key }
driver-published = published { $name } { $version } (sha256 { $sha })
driver-doc-written = documentation written to { $path }
audit-header = unsafe code sites:
audit-summary = { $pkg }: { $count } unsafe site(s), { $documented } with a SAFETY comment or # Safety section
audit-deps = dependencies (verified against Tsurugi.lock):
lint-unused-variable = unused variable: `{ $name }`
    .fix = if this is intentional, prefix it with an underscore: `_{ $name }`
lint-unused-mut = variable `{ $name }` does not need to be mutable
lint-unsafe-fn-no-safety = unsafe function `{ $name }` has no `# Safety` section in its documentation comment
comptime-eval-failed = evaluation of { $what } failed: { $detail }
comptime-panic = evaluation of { $what } panicked: { $detail }
manifest-invalid = invalid app manifest attribute: { $detail }
manifest-risky-normal = operation `{ $name }` looks hard to undo but its risk is `normal`; add `risk = needs_approval`
driver-manifest-written = wrote the manifest to { $path }
driver-no-app = this package has no `@app` attribute
driver-std-layer-dep = package `{ $package }` (`std = "{ $layer }"`) cannot depend on `{ $dep }`, which uses the higher layer `std = "{ $dep_layer }"` (§12.2; core < alloc < full)
