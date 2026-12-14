fn main() {
    // Recompile embedded SQLx migrations whenever files in migrations/ change.
    println!("cargo:rerun-if-changed=migrations");
}
