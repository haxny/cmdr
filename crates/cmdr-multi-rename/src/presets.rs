//! Saved Multi-Rename settings: named presets in the user's order (TC's F2
//! "Load/save settings" list), and the settings the last sheet closed with. Pure
//! list ops and types: the host keeps the lists and their files. The list rules
//! (`save_in`, `move_in`, `rename_in`, `delete_in`) are `cmdr-presets`', which
//! Synchronize folders' presets keep too; the seeds and Update are this sheet's own.

use serde::{Deserialize, Serialize};

pub use cmdr_presets::{MAX_PRESETS, PresetMove, PresetSaveRefusal, delete_in, move_in, rename_in, save_in};
use cmdr_presets::{Preset, name_key};
use cmdr_recents::RecentItem;

use super::mask::fill_counter_defaults;
use super::plan::{MaskSyntax, MultiRenameSpec};

/// One saved preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MultiRenamePreset {
    pub id: String,
    pub name: String,
    pub spec: MultiRenameSpec,
}

/// A preset as stored. Presets saved before the counter lived in the mask carry
/// the sheet's counter fields; loading folds them into the masks' counters, so
/// they keep producing the same names. Nothing writes them anymore.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPreset {
    id: String,
    name: String,
    spec: StoredSpec,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSpec {
    #[serde(flatten)]
    spec: MultiRenameSpec,
    counter_start: Option<i64>,
    counter_step: Option<i64>,
    counter_digits: Option<u32>,
}

impl<'de> Deserialize<'de> for MultiRenamePreset {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let StoredPreset { id, name, spec } = StoredPreset::deserialize(deserializer)?;
        let StoredSpec {
            mut spec,
            counter_start,
            counter_step,
            counter_digits,
        } = spec;
        let fill = |mask: &str| {
            fill_counter_defaults(
                mask,
                counter_start.unwrap_or(1),
                counter_step.unwrap_or(1),
                counter_digits.unwrap_or(1),
            )
        };
        // A foobar pattern's `[ … ]` is an optional section, never a counter.
        if spec.mask_syntax == MaskSyntax::Cmdr {
            spec.name_mask = fill(&spec.name_mask);
        }
        spec.extension_mask = fill(&spec.extension_mask);
        Ok(Self { id, name, spec })
    }
}

impl Preset for MultiRenamePreset {
    fn id(&self) -> &str {
        &self.id
    }

    fn set_id(&mut self, id: String) {
        self.id = id;
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

/// The presets, top to bottom, and whether this list ever took the seeds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresetList {
    pub entries: Vec<MultiRenamePreset>,
    /// The seeds went in (or the list's file was set aside, which isn't a new
    /// install). Never goes back to `false`, so a deleted seed stays deleted.
    pub seeded: bool,
    /// The newest seed version this list took. A list saved before seeds were
    /// versioned reads 0: [`stored_seed_version`] counts it as 1 when `seeded`.
    pub seed_version: u32,
}

/// What a list whose seeds are never to be added counts as having taken: a file
/// that was set aside isn't a new install, and its person didn't ask for more.
pub const SEEDS_NEVER_AGAIN: u32 = u32::MAX;

/// The seed version a list has taken. A list that took the seeds before they were
/// versioned (`seeded` with no version) took version 1.
fn stored_seed_version(list: &PresetList) -> u32 {
    match (list.seed_version, list.seeded) {
        (0, true) => 1,
        (version, _) => version,
    }
}

/// A preset Cmdr starts the list with ("Date and time", "Remove diacritics", …),
/// named in the UI language: the frontend owns the specs and the words, the
/// backend decides whether they go in.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PresetSeed {
    pub name: String,
    /// The Cmdr version that introduced this seed (1: the first four). A list takes
    /// each seed once: those whose version is above the list's.
    pub version: u32,
    pub spec: MultiRenameSpec,
}

/// Adds the seeds the list hasn't taken yet (a version above its own) after the
/// user's presets: none whose name the list already has, none past `max`. The list
/// then counts as having taken the newest version, so a seed deleted later stays
/// deleted. Returns whether anything changed.
pub fn seed_in(list: &mut PresetList, seeds: Vec<PresetSeed>, max: usize) -> bool {
    let stored = stored_seed_version(list);
    let Some(newest) = seeds.iter().map(|seed| seed.version).max().filter(|&v| v > stored) else {
        return false;
    };
    for PresetSeed { name, version, spec } in seeds {
        let key = name_key(&name);
        if version <= stored
            || key.is_empty()
            || list.entries.len() >= max
            || list.entries.iter().any(|p| p.key() == key)
        {
            continue;
        }
        list.entries.push(MultiRenamePreset {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.trim().to_string(),
            spec,
        });
    }
    list.seeded = true;
    list.seed_version = newest;
    true
}

/// Gives preset `id` these settings where it stands in the list, so updating a
/// preset doesn't renumber the menu. Returns whether anything changed.
pub fn update_spec_in(presets: &mut [MultiRenamePreset], id: &str, spec: &MultiRenameSpec) -> bool {
    match presets.iter_mut().find(|p| p.id == id) {
        Some(preset) if preset.spec != *spec => {
            preset.spec = spec.clone();
            true
        }
        _ => false,
    }
}

/// What the sheet closed with: its fields, and the preset they came from, so a
/// reopened sheet's Presets button names it (and says "edited" when the fields
/// moved off it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MultiRenameLastSettings {
    pub spec: MultiRenameSpec,
    pub preset_id: Option<String>,
}

/// The settings the sheet last closed with, so the next ⌃M opens where the last
/// one left off (TC keeps them too): the one entry of its own recents list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "StoredLastSpec")]
pub struct LastSpec {
    pub id: String,
    #[serde(flatten)]
    pub settings: MultiRenameLastSettings,
}

impl LastSpec {
    const ID: &'static str = "last";

    pub fn new(spec: MultiRenameSpec, preset_id: Option<String>) -> Self {
        Self {
            id: Self::ID.to_string(),
            settings: MultiRenameLastSettings { spec, preset_id },
        }
    }
}

/// `LastSpec` as stored, by this build or an older one: a file saved before the
/// sheet remembered its preset has none, and one saved while Cmdr's own presets
/// were a separate kind names the preset as `preset: { kind, id }`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredLastSpec {
    id: String,
    spec: MultiRenameSpec,
    #[serde(default)]
    preset_id: Option<String>,
    #[serde(default)]
    preset: Option<OlderLoadedPreset>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum OlderLoadedPreset {
    Saved {
        id: String,
    },
    /// One that shipped with Cmdr. Those are seeded presets now, with ids of their
    /// own, so the fields stay and no preset is named.
    BuiltIn {},
}

impl From<StoredLastSpec> for LastSpec {
    fn from(stored: StoredLastSpec) -> Self {
        let older = match stored.preset {
            Some(OlderLoadedPreset::Saved { id }) => Some(id),
            Some(OlderLoadedPreset::BuiltIn {}) | None => None,
        };
        Self {
            id: stored.id,
            settings: MultiRenameLastSettings {
                spec: stored.spec,
                preset_id: stored.preset_id.or(older),
            },
        }
    }
}

impl RecentItem for LastSpec {
    fn id(&self) -> &str {
        &self.id
    }

    fn set_id(&mut self, id: String) {
        self.id = id;
    }

    /// Always the same entry, so saving replaces it.
    fn dedupe_key(&self) -> String {
        Self::ID.to_string()
    }
}
