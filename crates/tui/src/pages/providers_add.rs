//! Add / edit-key provider flows: source picker (builtin vendors + custom
//! endpoint + known third-party catalog + custom registry), masked API-key
//! prompt, custom endpoint dialog, catalog provider picker, registry import.
//!
//! Every flow ends in `provider_runtime` so config.toml, credentials.json and
//! `/models` discovery stay in one place.

use ratatui::text::Line;

use omnicode_providers::catalog::CatalogImport;

use crate::catalog::{builtin_provider, builtin_providers};
use crate::keys::KeyEvent;
use crate::pages::providers_add_finish::{
    finish_builtin_add, finish_catalog_import, finish_custom_endpoint, finish_edit_key,
    finish_registry,
};
use crate::pages::providers_dialogs::{DialogField, DialogForm, DialogOutcome};
use crate::pages::widgets::{ChoiceOption, ChoicePicker, PickerOutcome};
use crate::provider_runtime;
use crate::state::AppState;
use crate::theme::Palette;

/// Result of a provider sub-flow.
#[derive(Debug, Clone, PartialEq)]
pub enum AddOutcome {
    Continue,
    Cancel,
    /// Flow finished: status line + optional provider ids to open the model
    /// picker for.
    Done {
        status: String,
        select: Option<Vec<String>>,
    },
    Notice(String),
}

enum Step {
    SourcePicker(ChoicePicker),
    ApiKey {
        provider_id: String,
        /// When true, edit the key of an existing row and refresh afterwards.
        edit: bool,
        form: DialogForm,
    },
    CustomEndpoint(DialogForm),
    CatalogPicker(ChoicePicker),
    CatalogApiKey {
        import: CatalogImport,
        form: DialogForm,
    },
    Registry(DialogForm),
}

/// One in-progress add/edit flow.
pub struct AddFlow {
    step: Step,
}

impl AddFlow {
    /// `Add provider` source picker: builtin vendors, then the three
    /// registry/endpoint options (old order).
    pub fn source_picker() -> Self {
        let mut options: Vec<ChoiceOption> = builtin_providers()
            .into_iter()
            .map(|p| ChoiceOption::new(format!("builtin:{}", p.id), p.label, p.description))
            .collect();
        options.push(ChoiceOption::new(
            "endpoint",
            "Custom endpoint",
            "Paste a base URL and an API key",
        ));
        options.push(ChoiceOption::new(
            "known",
            "Known third-party provider",
            "Pick from the models.dev catalog",
        ));
        options.push(ChoiceOption::new(
            "custom",
            "Custom registry (api.json)",
            "Import providers from a registry URL",
        ));
        let picker = ChoicePicker::new("Add provider", options)
            .with_hint("↑↓ navigate · ←→ page · Enter select · Esc cancel")
            .with_page_size(8);
        Self {
            step: Step::SourcePicker(picker),
        }
    }

    /// Edit the API key behind one provider row (grouped registry rows edit all
    /// provider ids at once).
    pub fn edit_key_prompt(provider_ids: Vec<String>, label: String) -> Self {
        let provider_id = provider_ids.first().cloned().unwrap_or_default();
        let replace = format!("Replaces the key currently saved for \"{label}\".");
        let form = DialogForm::new(
            &format!("Enter API key for {label}"),
            &[
                replace.as_str(),
                "Your key is saved locally in ~/.omnicode/credentials.json.",
            ],
            vec![DialogField::secret("API key", "")],
        );
        Self {
            step: Step::ApiKey {
                provider_id,
                edit: true,
                form,
            },
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> AddOutcome {
        match &mut self.step {
            Step::SourcePicker(picker) => match picker.handle_key(ev) {
                PickerOutcome::Continue => AddOutcome::Continue,
                PickerOutcome::Cancel => AddOutcome::Cancel,
                PickerOutcome::Select(value) => self.pick_source(value, state),
            },
            Step::ApiKey {
                provider_id,
                edit,
                form,
            } => match form.handle_key(ev) {
                DialogOutcome::Continue => AddOutcome::Continue,
                DialogOutcome::Cancel => AddOutcome::Cancel,
                DialogOutcome::Submit => {
                    let key = form.value("API key");
                    if key.is_empty() {
                        form.hint = Some("API key cannot be empty.".into());
                        return AddOutcome::Continue;
                    }
                    let id = provider_id.clone();
                    if *edit {
                        finish_edit_key(&id, &key, state)
                    } else {
                        let label = builtin_provider(&id)
                            .map(|p| p.label.to_string())
                            .unwrap_or_else(|| id.clone());
                        finish_builtin_add(&id, &key, &label, state)
                    }
                }
            },
            Step::CustomEndpoint(form) => match form.handle_key(ev) {
                DialogOutcome::Continue => AddOutcome::Continue,
                DialogOutcome::Cancel => AddOutcome::Cancel,
                DialogOutcome::Submit => finish_custom_endpoint(form, state),
            },
            Step::CatalogPicker(picker) => match picker.handle_key(ev) {
                PickerOutcome::Continue => AddOutcome::Continue,
                PickerOutcome::Cancel => AddOutcome::Cancel,
                PickerOutcome::Select(value) => self.pick_catalog(value),
            },
            Step::CatalogApiKey { import, form } => match form.handle_key(ev) {
                DialogOutcome::Continue => AddOutcome::Continue,
                DialogOutcome::Cancel => AddOutcome::Cancel,
                DialogOutcome::Submit => {
                    let key = form.value("API key");
                    if key.is_empty() {
                        form.hint = Some("API key cannot be empty.".into());
                        return AddOutcome::Continue;
                    }
                    let mut import = import.clone();
                    if import.base_url.is_empty() {
                        let base_url = form.value("Base URL");
                        if base_url.is_empty() {
                            form.hint = Some("Base URL cannot be empty.".into());
                            return AddOutcome::Continue;
                        }
                        import.base_url = base_url;
                    }
                    finish_catalog_import(&import, &key, state)
                }
            },
            Step::Registry(form) => match form.handle_key(ev) {
                DialogOutcome::Continue => AddOutcome::Continue,
                DialogOutcome::Cancel => AddOutcome::Cancel,
                DialogOutcome::Submit => finish_registry(form, state),
            },
        }
    }

    fn pick_source(&mut self, value: String, state: &mut AppState) -> AddOutcome {
        if let Some(vendor_id) = value.strip_prefix("builtin:") {
            let Some(p) = builtin_provider(vendor_id) else {
                return AddOutcome::Notice(format!("Unknown built-in provider \"{vendor_id}\"."));
            };
            let configured = state.config.providers.contains_key(p.id);
            let mut subtitles: Vec<String> = vec![format!("Get a key at {}", p.console_url)];
            if let Some(hint) = p.key_hint {
                subtitles.push(format!("Keys look like {hint}…"));
            }
            if configured {
                subtitles.push(format!(
                    "Replaces the key currently saved for \"{}\".",
                    p.id
                ));
            } else {
                subtitles.push("Your key is saved locally in ~/.omnicode/credentials.json.".into());
            }
            let sub_refs: Vec<&str> = subtitles.iter().map(|s| s.as_str()).collect();
            let form = DialogForm::new(
                &format!("Enter API key for {}", p.label),
                &sub_refs,
                vec![DialogField::secret("API key", "")],
            );
            self.step = Step::ApiKey {
                provider_id: p.id.to_string(),
                edit: false,
                form,
            };
            return AddOutcome::Continue;
        }
        match value.as_str() {
            "endpoint" => {
                let form = DialogForm::new(
                    "Add a custom provider",
                    &["Any OpenAI-compatible endpoint. Models are read from its /models route."],
                    vec![
                        DialogField::text("Base URL", "https://api.example.com/v1"),
                        DialogField::secret("API key (optional)", "(optional)"),
                        DialogField::cycle(
                            "Authentication",
                            &["Bearer token (Authorization: Bearer)", "None"],
                            "Bearer token (Authorization: Bearer)",
                        ),
                    ],
                )
                .validating_url();
                self.step = Step::CustomEndpoint(form);
                AddOutcome::Continue
            }
            "known" => match provider_runtime::fetch_catalog_options() {
                Ok(imports) => {
                    let options: Vec<ChoiceOption> = imports
                        .iter()
                        .map(|i| {
                            let desc = if i.base_url.is_empty() {
                                String::new()
                            } else {
                                i.base_url.clone()
                            };
                            ChoiceOption::new(i.provider_id.clone(), i.label.clone(), desc)
                        })
                        .collect();
                    if options.is_empty() {
                        AddOutcome::Notice(
                            "Catalog has no providers with supported wire types.".into(),
                        )
                    } else {
                        self.step = Step::CatalogPicker(
                            ChoicePicker::new("Select a provider", options)
                                .with_hint(
                                    "↑↓ navigate · ←→ page · Enter select · Esc cancel\n(type to search)",
                                )
                                .with_page_size(8)
                                .searchable(),
                        );
                        AddOutcome::Continue
                    }
                }
                Err(err) => AddOutcome::Notice(format!("Fetching catalog failed: {err}")),
            },
            "custom" => {
                let form = DialogForm::new(
                    "Import custom provider registry",
                    &["Paste an api.json URL; the Bearer token is optional."],
                    vec![
                        DialogField::text("Registry URL", "https://example.com/api.json"),
                        DialogField::secret("Bearer token (optional)", "(optional)"),
                    ],
                );
                self.step = Step::Registry(form);
                AddOutcome::Continue
            }
            _ => AddOutcome::Cancel,
        }
    }

    fn pick_catalog(&mut self, value: String) -> AddOutcome {
        let Ok(imports) = provider_runtime::fetch_catalog_options() else {
            return AddOutcome::Notice("Catalog fetch failed.".into());
        };
        let Some(import) = imports.into_iter().find(|i| i.provider_id == value) else {
            return AddOutcome::Notice(format!("Unknown catalog provider \"{value}\""));
        };
        let subtitle = if import.base_url.is_empty() {
            "The catalog declares no endpoint for this provider — enter its base URL.".to_string()
        } else {
            format!("Endpoint: {}", import.base_url)
        };
        let fields = if import.base_url.is_empty() {
            vec![
                DialogField::text("Base URL", "https://api.example.com/v1"),
                DialogField::secret("API key", ""),
            ]
        } else {
            vec![DialogField::secret("API key", "")]
        };
        let mut form = DialogForm::new(&format!("Enter API key for {}", import.label), &[], fields);
        form.subtitles = vec![subtitle];
        self.step = Step::CatalogApiKey { import, form };
        AddOutcome::Continue
    }

    pub fn lines(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        match &self.step {
            Step::SourcePicker(p) | Step::CatalogPicker(p) => p.lines_with_width(width, palette),
            Step::ApiKey { form, .. }
            | Step::CustomEndpoint(form)
            | Step::CatalogApiKey { form, .. }
            | Step::Registry(form) => form.lines(width, palette),
        }
    }
}
