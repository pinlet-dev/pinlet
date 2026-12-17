use crate::error::ConfigError;

use super::CURRENT_SCHEMA;

/// Schemas zero and one keep their field names. Serde adds the schema-two Web defaults.
pub(super) fn migrate(table: &mut toml::Table) -> Result<Option<u32>, ConfigError> {
    let found = match table.get("schema_version") {
        None => 0,
        Some(toml::Value::Integer(version)) if *version >= 0 => *version,
        // The typed decoder will report an invalid version field as a parse error.
        Some(_) => return Ok(None),
    };
    check_supported(found)?;
    if found == i64::from(CURRENT_SCHEMA) {
        return Ok(None);
    }

    table.insert(
        "schema_version".to_owned(),
        toml::Value::Integer(i64::from(CURRENT_SCHEMA)),
    );
    Ok(Some(found as u32))
}

pub(super) fn check_supported(found: i64) -> Result<(), ConfigError> {
    if found > i64::from(CURRENT_SCHEMA) {
        return Err(ConfigError::UnsupportedSchema {
            found,
            supported: CURRENT_SCHEMA,
        });
    }
    Ok(())
}
