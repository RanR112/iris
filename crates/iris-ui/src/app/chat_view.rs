//! Pure view-model helpers for the chat display modes.
//!
//! Filtering happens only here, in the UI layer. Provider context is always
//! built from the full message list by `IrisCore`, regardless of view mode.

use iris_common::{ChatViewMode, Message, Role};

pub(super) const AUTO_PROVIDER: &str = "auto";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PendingState {
    Sending,
    Failed(String),
}

/// In-flight or failed send attempt shown inline in the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingSend {
    pub conversation_id: String,
    /// Provider id chosen in the composer (`"auto"` is allowed).
    pub requested_provider: String,
    /// Provider actually handling the message. Known immediately for explicit
    /// providers; filled from the stored user message once `auto` resolves.
    pub resolved_provider: Option<String>,
    pub content: String,
    pub state: PendingState,
    /// True once the user message exists in the stored message list, so the
    /// renderer does not draw a duplicate optimistic bubble.
    pub user_message_persisted: bool,
    /// Number of stored messages in the conversation when the send started.
    pub base_message_count: usize,
}

impl PendingSend {
    /// Provider this attempt belongs to, if known.
    pub fn view_provider(&self) -> Option<&str> {
        self.resolved_provider
            .as_deref()
            .filter(|p| !p.is_empty())
            .or_else(|| {
                let requested = self.requested_provider.trim();
                (!requested.is_empty() && requested != AUTO_PROVIDER).then_some(requested)
            })
    }

    pub fn is_sending(&self) -> bool {
        matches!(self.state, PendingState::Sending)
    }

    pub fn is_failed(&self) -> bool {
        matches!(self.state, PendingState::Failed(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProviderTab {
    pub provider_id: String,
    /// Number of assistant answers stored for this provider.
    pub answer_count: usize,
    pub is_answering: bool,
    pub has_failed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum ChatItem<'a> {
    Message(&'a Message),
    HiddenGroup { provider_id: String, count: usize },
    Pending(&'a PendingSend),
}

fn pending_for<'a>(
    pending: Option<&'a PendingSend>,
    conversation_id: &str,
) -> Option<&'a PendingSend> {
    pending.filter(|p| p.conversation_id == conversation_id)
}

fn ensure_tab<'a>(tabs: &'a mut Vec<ProviderTab>, provider_id: &str) -> &'a mut ProviderTab {
    if let Some(position) = tabs.iter().position(|t| t.provider_id == provider_id) {
        return &mut tabs[position];
    }
    tabs.push(ProviderTab {
        provider_id: provider_id.to_string(),
        answer_count: 0,
        is_answering: false,
        has_failed: false,
    });
    tabs.last_mut().expect("tab was just pushed")
}

/// Tabs are the providers used by this chat, ordered by first appearance.
/// A provider chosen for an in-flight send appears immediately, before the
/// first answer arrives; merely selecting it in the composer adds no tab.
pub(super) fn provider_tabs(
    messages: &[Message],
    pending: Option<&PendingSend>,
    conversation_id: &str,
) -> Vec<ProviderTab> {
    let mut tabs: Vec<ProviderTab> = Vec::new();
    for message in messages {
        let Some(provider_id) = message.provider.as_deref().filter(|p| !p.is_empty()) else {
            continue;
        };
        let tab = ensure_tab(&mut tabs, provider_id);
        if message.role == Role::Assistant {
            tab.answer_count += 1;
        }
    }
    if let Some(pending) = pending_for(pending, conversation_id)
        && let Some(provider_id) = pending.view_provider()
    {
        let tab = ensure_tab(&mut tabs, provider_id);
        if pending.is_sending() {
            tab.is_answering = true;
        }
        if pending.is_failed() {
            tab.has_failed = true;
        }
    }
    tabs
}

/// Provider of the last assistant answer, falling back to the most recent
/// message with a provider, then to the pending attempt.
pub(super) fn default_active_tab(
    messages: &[Message],
    pending: Option<&PendingSend>,
    conversation_id: &str,
) -> Option<String> {
    if let Some(provider) = messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant)
        .and_then(|m| m.provider.clone())
        .filter(|p| !p.is_empty())
    {
        return Some(provider);
    }
    if let Some(provider) = messages
        .iter()
        .rev()
        .find_map(|m| m.provider.clone().filter(|p| !p.is_empty()))
    {
        return Some(provider);
    }
    pending_for(pending, conversation_id)
        .and_then(|p| p.view_provider())
        .map(str::to_string)
}

/// Keeps a stored tab selection when still valid, otherwise picks the default.
pub(super) fn effective_active_tab(
    tabs: &[ProviderTab],
    stored: Option<&str>,
    messages: &[Message],
    pending: Option<&PendingSend>,
    conversation_id: &str,
) -> Option<String> {
    if let Some(provider) = stored.filter(|p| tabs.iter().any(|t| t.provider_id == *p)) {
        return Some(provider.to_string());
    }
    if let Some(provider) = default_active_tab(messages, pending, conversation_id)
        && tabs.iter().any(|t| t.provider_id == provider)
    {
        return Some(provider);
    }
    tabs.first().map(|t| t.provider_id.clone())
}

fn flush_hidden<'a>(
    items: &mut Vec<ChatItem<'a>>,
    provider: &mut Option<&'a str>,
    count: &mut usize,
) {
    if let Some(provider_id) = provider.take() {
        if *count > 0 {
            items.push(ChatItem::HiddenGroup {
                provider_id: provider_id.to_string(),
                count: *count,
            });
        }
        *count = 0;
    }
}

/// Builds the list of items to render for the active display mode.
///
/// - Combined: every stored message in order, then the pending attempt.
/// - Per provider: messages for the active tab, with runs of hidden messages
///   collapsed into `HiddenGroup` markers. Messages without a provider
///   (shared/system/tool) stay visible in every tab.
pub(super) fn visible_items<'a>(
    messages: &'a [Message],
    mode: ChatViewMode,
    active_tab: Option<&str>,
    pending: Option<&'a PendingSend>,
    conversation_id: &str,
) -> Vec<ChatItem<'a>> {
    let pending = pending_for(pending, conversation_id);
    let mut items = Vec::new();
    if mode == ChatViewMode::Combined {
        items.extend(messages.iter().map(ChatItem::Message));
        if let Some(pending) = pending {
            items.push(ChatItem::Pending(pending));
        }
        return items;
    }

    let mut hidden_provider: Option<&'a str> = None;
    let mut hidden_count = 0usize;
    for message in messages {
        let provider = message.provider.as_deref().filter(|p| !p.is_empty());
        match provider {
            None => {
                flush_hidden(&mut items, &mut hidden_provider, &mut hidden_count);
                items.push(ChatItem::Message(message));
            }
            Some(p) if Some(p) == active_tab => {
                flush_hidden(&mut items, &mut hidden_provider, &mut hidden_count);
                items.push(ChatItem::Message(message));
            }
            Some(p) => {
                if hidden_provider == Some(p) {
                    hidden_count += 1;
                } else {
                    flush_hidden(&mut items, &mut hidden_provider, &mut hidden_count);
                    hidden_provider = Some(p);
                    hidden_count = 1;
                }
            }
        }
    }
    if let Some(pending) = pending {
        match pending.view_provider() {
            Some(provider) if Some(provider) == active_tab => {
                flush_hidden(&mut items, &mut hidden_provider, &mut hidden_count);
                items.push(ChatItem::Pending(pending));
            }
            Some(provider) => {
                if hidden_provider == Some(provider) {
                    hidden_count += 1;
                } else {
                    flush_hidden(&mut items, &mut hidden_provider, &mut hidden_count);
                    hidden_provider = Some(provider);
                    hidden_count = 1;
                }
            }
            None => {
                flush_hidden(&mut items, &mut hidden_provider, &mut hidden_count);
                items.push(ChatItem::Pending(pending));
            }
        }
    }
    flush_hidden(&mut items, &mut hidden_provider, &mut hidden_count);
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, role: Role, provider: Option<&str>, content: &str) -> Message {
        Message {
            id: id.to_string(),
            conversation_id: "conv".to_string(),
            role,
            provider: provider.map(str::to_string),
            account_id: None,
            source: "harness".to_string(),
            content: content.to_string(),
            idempotency_key: None,
            created_at: 0,
        }
    }

    fn pending(provider: &str, state: PendingState) -> PendingSend {
        PendingSend {
            conversation_id: "conv".to_string(),
            requested_provider: provider.to_string(),
            resolved_provider: (provider != AUTO_PROVIDER).then(|| provider.to_string()),
            content: "hello".to_string(),
            state,
            user_message_persisted: false,
            base_message_count: 0,
        }
    }

    fn exchange(provider: &str, question: &str) -> Vec<Message> {
        vec![
            message("u", Role::User, Some(provider), question),
            message("a", Role::Assistant, Some(provider), "answer"),
        ]
    }

    #[test]
    fn tabs_follow_first_use_order_and_count_answers() {
        let mut messages = exchange("opencode", "q1");
        messages.push(message("u2", Role::User, Some("claude"), "q2"));
        messages.push(message("a2", Role::Assistant, Some("claude"), "a2"));
        messages.push(message("a3", Role::Assistant, Some("opencode"), "a3"));
        let tabs = provider_tabs(&messages, None, "conv");
        let summary: Vec<(&str, usize)> = tabs
            .iter()
            .map(|t| (t.provider_id.as_str(), t.answer_count))
            .collect();
        assert_eq!(summary, vec![("opencode", 2), ("claude", 1)]);
    }

    #[test]
    fn pending_provider_adds_tab_before_first_answer() {
        let messages = exchange("opencode", "q1");
        let pending = pending("claude", PendingState::Sending);
        let tabs = provider_tabs(&messages, Some(&pending), "conv");
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[1].provider_id, "claude");
        assert_eq!(tabs[1].answer_count, 0);
        assert!(tabs[1].is_answering);
        assert!(!tabs[1].has_failed);

        let failed = pending_with(Some("gemini"), PendingState::Failed("boom".into()));
        let tabs = provider_tabs(&messages, Some(&failed), "conv");
        assert_eq!(tabs[1].provider_id, "gemini");
        assert!(tabs[1].has_failed);
        assert!(!tabs[1].is_answering);
    }

    fn pending_with(provider: Option<&str>, state: PendingState) -> PendingSend {
        PendingSend {
            conversation_id: "conv".to_string(),
            requested_provider: AUTO_PROVIDER.to_string(),
            resolved_provider: provider.map(str::to_string),
            content: "hello".to_string(),
            state,
            user_message_persisted: false,
            base_message_count: 0,
        }
    }

    #[test]
    fn unresolved_auto_adds_no_tab_until_resolved() {
        let messages = exchange("opencode", "q1");
        let unresolved = pending_with(None, PendingState::Sending);
        assert_eq!(provider_tabs(&messages, Some(&unresolved), "conv").len(), 1);
        let resolved = pending_with(Some("gemini"), PendingState::Sending);
        let tabs = provider_tabs(&messages, Some(&resolved), "conv");
        assert_eq!(tabs.len(), 2);
        assert!(tabs[1].is_answering);
    }

    #[test]
    fn default_tab_uses_last_answer_provider() {
        let mut messages = exchange("opencode", "q1");
        messages.extend(exchange("claude", "q2"));
        // Last question targets opencode, but the last answer is from claude.
        messages.push(message("u3", Role::User, Some("opencode"), "q3"));
        assert_eq!(
            default_active_tab(&messages, None, "conv").as_deref(),
            Some("claude")
        );
        let only_question = vec![message("u", Role::User, Some("gemini"), "q")];
        assert_eq!(
            default_active_tab(&only_question, None, "conv").as_deref(),
            Some("gemini")
        );
    }

    #[test]
    fn effective_tab_keeps_valid_selection_or_falls_back() {
        let mut messages = exchange("opencode", "q1");
        messages.extend(exchange("claude", "q2"));
        let tabs = provider_tabs(&messages, None, "conv");
        assert_eq!(
            effective_active_tab(&tabs, Some("opencode"), &messages, None, "conv").as_deref(),
            Some("opencode")
        );
        assert_eq!(
            effective_active_tab(&tabs, Some("ghost"), &messages, None, "conv").as_deref(),
            Some("claude")
        );
        assert_eq!(effective_active_tab(&[], None, &[], None, "conv"), None);
    }

    #[test]
    fn combined_shows_everything_in_order_with_pending_last() {
        let mut messages = exchange("opencode", "q1");
        messages.extend(exchange("claude", "q2"));
        let pending = pending("claude", PendingState::Sending);
        let items = visible_items(
            &messages,
            ChatViewMode::Combined,
            Some("opencode"),
            Some(&pending),
            "conv",
        );
        assert_eq!(items.len(), messages.len() + 1);
        assert!(matches!(items[0], ChatItem::Message(_)));
        assert_eq!(items.last(), Some(&ChatItem::Pending(&pending)));
    }

    #[test]
    fn per_provider_filters_and_groups_hidden_runs() {
        let mut messages = exchange("opencode", "q1");
        messages.extend(exchange("claude", "q2"));
        messages.extend(exchange("opencode", "q3"));

        let opencode_items = visible_items(
            &messages,
            ChatViewMode::PerProvider,
            Some("opencode"),
            None,
            "conv",
        );
        assert_eq!(opencode_items.len(), 5);
        assert!(matches!(opencode_items[0], ChatItem::Message(_)));
        assert!(matches!(opencode_items[1], ChatItem::Message(_)));
        assert_eq!(
            opencode_items[2],
            ChatItem::HiddenGroup {
                provider_id: "claude".to_string(),
                count: 2
            }
        );
        assert!(matches!(opencode_items[3], ChatItem::Message(_)));
        assert!(matches!(opencode_items[4], ChatItem::Message(_)));

        let claude_items = visible_items(
            &messages,
            ChatViewMode::PerProvider,
            Some("claude"),
            None,
            "conv",
        );
        assert_eq!(claude_items.len(), 4);
        assert_eq!(
            claude_items[0],
            ChatItem::HiddenGroup {
                provider_id: "opencode".to_string(),
                count: 2
            }
        );
        assert!(matches!(claude_items[1], ChatItem::Message(_)));
        assert!(matches!(claude_items[2], ChatItem::Message(_)));
        assert_eq!(
            claude_items[3],
            ChatItem::HiddenGroup {
                provider_id: "opencode".to_string(),
                count: 2
            }
        );
    }

    #[test]
    fn per_provider_splits_hidden_runs_by_provider() {
        let messages = vec![
            message("a1", Role::User, Some("claude"), "q1"),
            message("a2", Role::User, Some("gemini"), "q2"),
            message("a3", Role::User, Some("opencode"), "q3"),
        ];
        let items = visible_items(
            &messages,
            ChatViewMode::PerProvider,
            Some("opencode"),
            None,
            "conv",
        );
        assert_eq!(
            items[0],
            ChatItem::HiddenGroup {
                provider_id: "claude".to_string(),
                count: 1
            }
        );
        assert_eq!(
            items[1],
            ChatItem::HiddenGroup {
                provider_id: "gemini".to_string(),
                count: 1
            }
        );
        assert!(matches!(items[2], ChatItem::Message(_)));
    }

    #[test]
    fn providerless_messages_stay_visible_in_every_tab() {
        let messages = vec![
            message("u1", Role::User, Some("opencode"), "q1"),
            message("t1", Role::Tool, None, "tool output"),
            message("s1", Role::System, None, "shared via MCP"),
            message("u2", Role::User, Some("claude"), "q2"),
        ];
        let items = visible_items(
            &messages,
            ChatViewMode::PerProvider,
            Some("opencode"),
            None,
            "conv",
        );
        assert_eq!(items.len(), 4);
        assert!(matches!(items[0], ChatItem::Message(_)));
        assert!(matches!(items[1], ChatItem::Message(_)));
        assert!(matches!(items[2], ChatItem::Message(_)));
        assert_eq!(
            items[3],
            ChatItem::HiddenGroup {
                provider_id: "claude".to_string(),
                count: 1
            }
        );

        // Providerless messages between hidden runs keep both runs separate.
        let broken = vec![
            message("u1", Role::User, Some("claude"), "q1"),
            message("t1", Role::Tool, None, "tool output"),
            message("u2", Role::User, Some("claude"), "q2"),
        ];
        let items = visible_items(
            &broken,
            ChatViewMode::PerProvider,
            Some("opencode"),
            None,
            "conv",
        );
        assert_eq!(items.len(), 3);
        assert_eq!(
            items[0],
            ChatItem::HiddenGroup {
                provider_id: "claude".to_string(),
                count: 1
            }
        );
        assert!(matches!(items[1], ChatItem::Message(_)));
        assert_eq!(
            items[2],
            ChatItem::HiddenGroup {
                provider_id: "claude".to_string(),
                count: 1
            }
        );
    }

    #[test]
    fn per_provider_shows_pending_in_its_tab_or_hides_it() {
        let messages = exchange("opencode", "q1");
        let pending = pending("claude", PendingState::Sending);
        let claude_items = visible_items(
            &messages,
            ChatViewMode::PerProvider,
            Some("claude"),
            Some(&pending),
            "conv",
        );
        assert_eq!(
            claude_items[0],
            ChatItem::HiddenGroup {
                provider_id: "opencode".to_string(),
                count: 2
            }
        );
        assert_eq!(claude_items.last(), Some(&ChatItem::Pending(&pending)));

        let opencode_items = visible_items(
            &messages,
            ChatViewMode::PerProvider,
            Some("opencode"),
            Some(&pending),
            "conv",
        );
        assert_eq!(
            opencode_items.last(),
            Some(&ChatItem::HiddenGroup {
                provider_id: "claude".to_string(),
                count: 1
            })
        );
    }

    #[test]
    fn unresolved_auto_pending_is_visible_in_all_tabs() {
        let messages = exchange("opencode", "q1");
        let pending = pending_with(None, PendingState::Sending);
        for tab in ["opencode", "claude"] {
            let items = visible_items(
                &messages,
                ChatViewMode::PerProvider,
                Some(tab),
                Some(&pending),
                "conv",
            );
            assert_eq!(items.last(), Some(&ChatItem::Pending(&pending)));
        }
    }

    #[test]
    fn pending_from_another_conversation_is_ignored() {
        let messages = exchange("opencode", "q1");
        let mut foreign = pending("claude", PendingState::Sending);
        foreign.conversation_id = "other".to_string();
        assert_eq!(provider_tabs(&messages, Some(&foreign), "conv").len(), 1);
        let items = visible_items(
            &messages,
            ChatViewMode::Combined,
            None,
            Some(&foreign),
            "conv",
        );
        assert_eq!(items.len(), messages.len());
    }
}
