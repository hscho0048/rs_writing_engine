pub const ALLOWED_LICENSES: &[&str] = &[
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "Unicode-3.0",
];

pub const BLOCKED_LICENSES: &[&str] = &["GPL", "AGPL"];

pub fn is_license_allowed(spdx: &str) -> bool {
    ALLOWED_LICENSES.contains(&spdx)
}
