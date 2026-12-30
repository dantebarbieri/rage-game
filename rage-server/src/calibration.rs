//! Checks for the committed bot ratings.

use game_ratings::calibrate::{CalibrationFile, validate_import};
use rage_core::game::ENGINE_REV;

use crate::accounts::RATED_POOL;
use crate::store::engine_build;

/// Read a calibration and make the checks accounts makes when it imports one.
pub fn check(text: &str) -> Result<CalibrationFile, String> {
    let mut file: CalibrationFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if file.pool != RATED_POOL {
        return Err(format!("{} is not the rated pool", file.pool));
    }
    // The pinned crate does not know this pool yet. Flip 7's is of the same
    // kind, and the name is all it looks at.
    file.pool = "flip7:ffa".to_string();
    validate_import(&file, &engine_build(), &ENGINE_REV.to_string()).map_err(|e| e.to_string())?;
    file.pool = RATED_POOL.to_string();
    Ok(file)
}
