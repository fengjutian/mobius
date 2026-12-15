//! Platform-independent clipboard offers, format negotiation, and paste lifecycle.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFormat {
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardOperation {
    Copy,
    Cut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardOffer<SourceId> {
    pub source: Option<SourceId>,
    pub operation: ClipboardOperation,
    pub formats: Vec<ClipboardFormat>,
    pub sensitive: bool,
    pub expires_at_ms: Option<u64>,
}

impl<SourceId> ClipboardOffer<SourceId> {
    pub fn new(
        source: Option<SourceId>,
        operation: ClipboardOperation,
        formats: impl IntoIterator<Item = ClipboardFormat>,
    ) -> Self {
        let mut normalized = Vec::new();
        for mut format in formats {
            format.mime = format.mime.trim().to_ascii_lowercase();
            if !format.mime.is_empty()
                && !normalized
                    .iter()
                    .any(|item: &ClipboardFormat| item.mime == format.mime)
            {
                normalized.push(format);
            }
        }
        Self {
            source,
            operation,
            formats: normalized,
            sensitive: false,
            expires_at_ms: None,
        }
    }

    pub fn sensitive_until(mut self, expires_at_ms: u64) -> Self {
        self.sensitive = true;
        self.expires_at_ms = Some(expires_at_ms);
        self
    }

    pub fn format(&self, mime: &str) -> Option<&[u8]> {
        let mime = mime.trim();
        self.formats
            .iter()
            .find(|format| format.mime.eq_ignore_ascii_case(mime))
            .map(|format| format.data.as_slice())
    }

    pub fn preferred_format<'a>(&'a self, accepted: &[&str]) -> Option<&'a ClipboardFormat> {
        accepted.iter().find_map(|mime| {
            self.formats
                .iter()
                .find(|format| format.mime.eq_ignore_ascii_case(mime.trim()))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasteToken(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasteRequest {
    pub token: PasteToken,
    pub accepted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastePreview {
    pub mime: String,
    pub data: Vec<u8>,
    pub operation: ClipboardOperation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardEvent<SourceId> {
    Write(ClipboardOffer<SourceId>),
    ClearSystemClipboard,
    PreviewReady(PastePreview),
    PasteCommitted {
        mime: String,
        operation: ClipboardOperation,
    },
    CutConsumed(SourceId),
    PasteFailed(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardState<SourceId> {
    offer: Option<ClipboardOffer<SourceId>>,
    preview: Option<PastePreview>,
    request_version: u64,
    active_request: Option<PasteToken>,
}

impl<SourceId: Clone + Eq> Default for ClipboardState<SourceId> {
    fn default() -> Self {
        Self {
            offer: None,
            preview: None,
            request_version: 0,
            active_request: None,
        }
    }
}

impl<SourceId: Clone + Eq> ClipboardState<SourceId> {
    pub fn offer(&self) -> Option<&ClipboardOffer<SourceId>> {
        self.offer.as_ref()
    }
    pub fn preview(&self) -> Option<&PastePreview> {
        self.preview.as_ref()
    }

    pub fn write(&mut self, offer: ClipboardOffer<SourceId>) -> ClipboardEvent<SourceId> {
        self.cancel_request();
        self.offer = Some(offer.clone());
        ClipboardEvent::Write(offer)
    }

    /// Clears expired sensitive data and asks the adapter to clear the OS clipboard.
    pub fn expire(&mut self, now_ms: u64) -> Option<ClipboardEvent<SourceId>> {
        let expired = self.offer.as_ref().is_some_and(|offer| {
            offer.sensitive
                && offer
                    .expires_at_ms
                    .is_some_and(|deadline| now_ms >= deadline)
        });
        if !expired {
            return None;
        }
        self.offer = None;
        self.preview = None;
        self.cancel_request();
        Some(ClipboardEvent::ClearSystemClipboard)
    }

    /// Starts an adapter read. Accepted MIME types are ordered by preference.
    pub fn request_paste(&mut self, accepted: impl IntoIterator<Item = String>) -> PasteRequest {
        self.request_version = self.request_version.wrapping_add(1).max(1);
        let token = PasteToken(self.request_version);
        self.active_request = Some(token);
        self.preview = None;
        PasteRequest {
            token,
            accepted: accepted
                .into_iter()
                .map(|mime| mime.trim().to_ascii_lowercase())
                .filter(|mime| !mime.is_empty())
                .collect(),
        }
    }

    /// Accepts only the newest asynchronous system clipboard result.
    pub fn resolve_paste(
        &mut self,
        token: PasteToken,
        offer: Result<ClipboardOffer<SourceId>, String>,
        accepted: &[&str],
    ) -> Option<ClipboardEvent<SourceId>> {
        if self.active_request != Some(token) {
            return None;
        }
        self.active_request = None;
        match offer {
            Ok(offer) => {
                let format = offer.preferred_format(accepted)?;
                let preview = PastePreview {
                    mime: format.mime.clone(),
                    data: format.data.clone(),
                    operation: offer.operation,
                };
                self.offer = Some(offer);
                self.preview = Some(preview.clone());
                Some(ClipboardEvent::PreviewReady(preview))
            }
            Err(error) => Some(ClipboardEvent::PasteFailed(error.trim().to_owned())),
        }
    }

    /// Commits the preview as one semantic paste operation and consumes a cut source once.
    pub fn commit_preview(&mut self) -> Vec<ClipboardEvent<SourceId>> {
        let Some(preview) = self.preview.take() else {
            return Vec::new();
        };
        let mut events = vec![ClipboardEvent::PasteCommitted {
            mime: preview.mime,
            operation: preview.operation,
        }];
        if preview.operation == ClipboardOperation::Cut {
            if let Some(source) = self.offer.as_ref().and_then(|offer| offer.source.clone()) {
                events.push(ClipboardEvent::CutConsumed(source));
            }
            if let Some(offer) = &mut self.offer {
                offer.operation = ClipboardOperation::Copy;
            }
        }
        events
    }

    pub fn cancel_preview(&mut self) -> Option<ClipboardEvent<SourceId>> {
        let had_state = self.preview.take().is_some() || self.active_request.take().is_some();
        had_state.then_some(ClipboardEvent::Cancelled)
    }

    fn cancel_request(&mut self) {
        self.request_version = self.request_version.wrapping_add(1).max(1);
        self.active_request = None;
        self.preview = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(mime: &str, data: &str) -> ClipboardFormat {
        ClipboardFormat {
            mime: mime.into(),
            data: data.as_bytes().to_vec(),
        }
    }

    #[test]
    fn offer_normalizes_formats_and_negotiates_preference() {
        let offer = ClipboardOffer::<u8>::new(
            None,
            ClipboardOperation::Copy,
            [
                format(" TEXT/PLAIN ", "plain"),
                format("text/html", "html"),
                format("text/plain", "duplicate"),
            ],
        );
        assert_eq!(offer.formats.len(), 2);
        assert_eq!(
            offer
                .preferred_format(&["text/html", "text/plain"])
                .unwrap()
                .data,
            b"html"
        );
    }

    #[test]
    fn stale_async_result_is_ignored_and_newest_builds_preview() {
        let mut state = ClipboardState::<u8>::default();
        let stale = state.request_paste(["text/plain".into()]).token;
        let current = state.request_paste(["text/plain".into()]).token;
        let offer =
            ClipboardOffer::new(None, ClipboardOperation::Copy, [format("text/plain", "hi")]);
        assert_eq!(
            state.resolve_paste(stale, Ok(offer.clone()), &["text/plain"]),
            None
        );
        assert!(matches!(
            state.resolve_paste(current, Ok(offer), &["text/plain"]),
            Some(ClipboardEvent::PreviewReady(_))
        ));
    }

    #[test]
    fn cut_is_consumed_once_after_preview_commit() {
        let mut state = ClipboardState::<u8>::default();
        let request = state.request_paste(["text/plain".into()]);
        let offer = ClipboardOffer::new(
            Some(7),
            ClipboardOperation::Cut,
            [format("text/plain", "move")],
        );
        state.resolve_paste(request.token, Ok(offer), &["text/plain"]);
        assert_eq!(
            state.commit_preview(),
            vec![
                ClipboardEvent::PasteCommitted {
                    mime: "text/plain".into(),
                    operation: ClipboardOperation::Cut
                },
                ClipboardEvent::CutConsumed(7),
            ]
        );
        assert_eq!(state.offer().unwrap().operation, ClipboardOperation::Copy);
        assert!(state.commit_preview().is_empty());
    }

    #[test]
    fn sensitive_offer_expires_at_deadline() {
        let mut state = ClipboardState::<u8>::default();
        let offer = ClipboardOffer::new(
            None,
            ClipboardOperation::Copy,
            [format("text/plain", "secret")],
        )
        .sensitive_until(500);
        state.write(offer);
        assert_eq!(state.expire(499), None);
        assert_eq!(
            state.expire(500),
            Some(ClipboardEvent::ClearSystemClipboard)
        );
        assert_eq!(state.offer(), None);
    }
}
