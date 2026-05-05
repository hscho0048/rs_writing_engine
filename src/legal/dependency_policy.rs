#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyPolicyCheck {
    pub name: String,
    pub version: String,
    pub spdx_license: String,
    pub commercial_safe: bool,
}

impl DependencyPolicyCheck {
    pub fn new(
        name: impl Into<String>,
        version: impl Into<String>,
        spdx_license: impl Into<String>,
    ) -> Self {
        let spdx_license = spdx_license.into();
        let commercial_safe = crate::legal::license_policy::is_license_allowed(&spdx_license);
        Self {
            name: name.into(),
            version: version.into(),
            spdx_license,
            commercial_safe,
        }
    }
}
