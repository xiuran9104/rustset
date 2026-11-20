use rustset_framework_security::{CurrentUser, Permission};
use rustset_framework_web::AppError;

pub fn require(user: &CurrentUser, code: &str) -> Result<(), AppError> {
    let permission = Permission::new(code).map_err(|_| AppError::internal("invalid policy"))?;
    if user.can(&permission) {
        Ok(())
    } else {
        Err(AppError::forbidden("permission denied"))
    }
}
