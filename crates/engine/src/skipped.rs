const SKIPPED: [&str; 5] = ["node_modules", "dist", "build", "coverage", "target"];

/// Dependencies, build output and hidden folders are never part of the project's own code.
pub fn is_skipped(directory_name: &str) -> bool {
    directory_name.starts_with('.') || SKIPPED.contains(&directory_name)
}
