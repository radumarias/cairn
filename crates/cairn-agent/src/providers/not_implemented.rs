//! A provider Cairn knows about but has no adapter for yet.

use crate::{AgentError, BoxFuture, Detection, Provider, Request, Response, Status};

/// Listed by [`crate::detect_all`] with [`Status::NotImplemented`]; every
/// request fails with [`AgentError::NotImplemented`].
#[derive(Debug, Clone, Copy)]
pub struct NotImplemented {
    id: &'static str,
    name: &'static str,
}

impl NotImplemented {
    /// A placeholder for the provider `id`, shown as `name`.
    pub const fn new(id: &'static str, name: &'static str) -> Self {
        NotImplemented { id, name }
    }
}

impl Provider for NotImplemented {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        Box::pin(async move {
            Detection::new(self.id, self.name, Status::NotImplemented)
                .with_detail(format!("Cairn cannot use {} yet.", self.name))
        })
    }

    fn complete(&self, _req: Request) -> BoxFuture<'_, Result<Response, AgentError>> {
        Box::pin(async move { Err(AgentError::NotImplemented { provider: self.id }) })
    }
}
