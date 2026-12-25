use std::sync::Arc;

use genio_secrets::{SecretStore, create_default_secret_store};

pub fn create_platform_secret_store() -> Arc<dyn SecretStore> {
    create_default_secret_store()
}
