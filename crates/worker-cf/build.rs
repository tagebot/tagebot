fn main() {
    // worker-macros 0.5 uses syn's full AST API without enabling syn/full.
    // Under resolver v2, enable it in the build dependency context used by
    // proc macros and keep a compile-time reference so Cargo retains the edge.
    let _ = std::any::type_name::<syn::Item>();
}
