//! Named controls for the control channel (M26): `ui.find`, and `ui.click` by name.
//!
//! While a channel is attached, the app turns on egui's AccessKit tree and keeps, at the end
//! of every frame, the named controls it drew: their accessible name, role, place and state.
//! A request then names a control the way craft-automation's targets do,
//! `{name, role?, within?, index?}`, and gets its place to click. This works on crates.io
//! egui: the pass state with its AccessKit nodes and widget rects is public while the frame
//! runs (egui takes the nodes away when the frame ends, hence the copy).
//!
//! A name matches ignoring case, surrounding white space and one trailing `:`; `role` is an
//! AccessKit role name (`Button`, `CheckBox`, `TextInput`, ...), ignoring case; `within` is
//! the name of any enclosing node. Controls are in reading order: background layers before
//! windows and popups, then top to bottom and left to right.

use egui::{Context, Id, LayerId, Order, Pos2, Rect, accesskit};
use serde_json::{Map, Value, json};

/// The largest `index` a target takes.
const MAX_INDEX: usize = 1024;
/// The most controls kept per frame: a runaway list must not grow without end.
const MAX_CONTROLS: usize = 20_000;
/// How far up the tree `within` looks.
const MAX_DEPTH: usize = 64;
/// The longest name a target may give.
const MAX_NAME: usize = 256;

/// One named control of the last frame.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Named {
    name: String,
    role: String,
    rect: Rect,
    layer: LayerId,
    enabled: bool,
    focused: bool,
    /// Another layer is on top at the control's centre: a click there would not reach it.
    covered: bool,
    value: Option<String>,
    toggled: Option<Value>,
    /// The names of the nodes around it, nearest first.
    ancestors: Vec<String>,
}

/// A control a request names.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Target {
    name: String,
    role: Option<String>,
    within: Option<String>,
    index: Option<usize>,
}

/// Why a target found no single control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Missed {
    pub(super) code: &'static str,
    pub(super) message: String,
}

impl Target {
    /// The target in `params`, or `None` when they name no control (no `name`).
    pub(super) fn from_params(params: &Value) -> Result<Option<Target>, String> {
        let field = |key: &str| params.get(key).filter(|value| !value.is_null());
        let Some(name) = field("name") else {
            return Ok(None);
        };
        let text = |key: &str, value: &Value| -> Result<String, String> {
            let text = value
                .as_str()
                .ok_or_else(|| format!("\"{key}\" must be text"))?;
            if text.chars().count() > MAX_NAME {
                return Err(format!("\"{key}\" is longer than {MAX_NAME} characters"));
            }
            Ok(text.to_owned())
        };
        let name = text("name", name)?;
        if plain(&name).is_empty() {
            return Err("\"name\" must not be empty".to_owned());
        }
        let role = field("role").map(|value| text("role", value)).transpose()?;
        let within = field("within")
            .map(|value| text("within", value))
            .transpose()?;
        let index = field("index")
            .map(|value| {
                value
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .filter(|&index| index <= MAX_INDEX)
                    .ok_or_else(|| format!("\"index\" must be a whole number up to {MAX_INDEX}"))
            })
            .transpose()?;
        Ok(Some(Target {
            name,
            role,
            within,
            index,
        }))
    }

    fn matches(&self, control: &Named) -> bool {
        same(&control.name, &self.name)
            && self
                .role
                .as_deref()
                .is_none_or(|role| control.role.eq_ignore_ascii_case(role.trim()))
            && self.within.as_deref().is_none_or(|within| {
                control
                    .ancestors
                    .iter()
                    .any(|ancestor| same(ancestor, within))
            })
    }

    /// The one control this target names in `controls`.
    pub(super) fn find<'a>(&self, controls: Option<&'a [Named]>) -> Result<&'a Named, Missed> {
        let controls = controls.ok_or_else(|| Missed {
            code: "no-tree",
            message: "no controls known yet: send the request after a frame was drawn".to_owned(),
        })?;
        let found: Vec<&Named> = controls
            .iter()
            .filter(|control| self.matches(control))
            .collect();
        let missing = || Missed {
            code: "no-control",
            message: format!("no control matches {:?}", self.name),
        };
        match self.index {
            Some(index) => found.get(index).copied().ok_or_else(missing),
            None => match found.as_slice() {
                [] => Err(missing()),
                [one] => Ok(one),
                many => Err(Missed {
                    code: "ambiguous",
                    message: format!(
                        "{} controls match {:?}: give \"role\", \"within\" or \"index\"",
                        many.len(),
                        self.name
                    ),
                }),
            },
        }
    }
}

impl Named {
    /// Where a click on it lands: its centre, unless another layer covers it there.
    pub(super) fn click_point(&self) -> Result<Pos2, Missed> {
        if self.covered {
            return Err(Missed {
                code: "covered",
                message: format!("{:?} is covered by another window", self.name),
            });
        }
        Ok(self.rect.center())
    }

    /// What `ui.find` answers: `{name, role, rect: [x, y, width, height], enabled,
    /// focused, covered, value?, toggled?}`, in points (craft-automation's shape, plus
    /// `covered`).
    pub(super) fn describe(&self) -> Value {
        let mut out = Map::new();
        out.insert("name".into(), json!(self.name));
        out.insert("role".into(), json!(self.role));
        out.insert(
            "rect".into(),
            json!([
                self.rect.left(),
                self.rect.top(),
                self.rect.width(),
                self.rect.height()
            ]),
        );
        out.insert("enabled".into(), json!(self.enabled));
        out.insert("focused".into(), json!(self.focused));
        out.insert("covered".into(), json!(self.covered));
        if let Some(value) = &self.value {
            out.insert("value".into(), json!(value));
        }
        if let Some(toggled) = &self.toggled {
            out.insert("toggled".into(), toggled.clone());
        }
        Value::Object(out)
    }
}

/// The named controls the frame running on `ctx` has drawn, in reading order; `None` while
/// the frame has no AccessKit tree (the first frame after it was turned on). Called at the
/// end of the app's `ui`, before egui ends the frame and takes the tree.
pub(super) fn snapshot(ctx: &Context) -> Option<Vec<Named>> {
    let focused = ctx.memory(|memory| memory.focused());
    let mut controls = ctx.viewport(|viewport| {
        let pass = &viewport.this_pass;
        let state = pass.accesskit_state.as_ref()?;
        let name_of = |id: &Id| {
            state
                .nodes
                .get(id)
                .and_then(accesskit::Node::label)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        };
        let mut controls = Vec::new();
        for (_, widgets) in pass.widgets.layers() {
            for widget in widgets {
                if controls.len() >= MAX_CONTROLS {
                    break;
                }
                if !widget.visible {
                    continue;
                }
                let Some(node) = state.nodes.get(&widget.id) else {
                    continue;
                };
                let Some(name) = name_of(&widget.id) else {
                    continue;
                };
                let mut ancestors = Vec::new();
                let mut at = widget.id;
                for _ in 0..MAX_DEPTH {
                    let Some(&parent) = state.parent_map.get(&at) else {
                        break;
                    };
                    if parent == at {
                        break;
                    }
                    if let Some(name) = name_of(&parent) {
                        ancestors.push(name);
                    }
                    at = parent;
                }
                controls.push(Named {
                    name,
                    role: format!("{:?}", node.role()),
                    rect: widget.rect,
                    layer: widget.layer_id,
                    enabled: widget.enabled && !node.is_disabled(),
                    focused: focused == Some(widget.id),
                    covered: false,
                    value: node.value().map(str::to_owned),
                    toggled: node.toggled().map(|toggled| match toggled {
                        accesskit::Toggled::True => json!(true),
                        accesskit::Toggled::False => json!(false),
                        accesskit::Toggled::Mixed => json!("mixed"),
                    }),
                    ancestors,
                });
            }
        }
        Some(controls)
    })?;
    // Outside the viewport's lock: which layer is on top at each centre.
    ctx.memory(|memory| {
        for control in &mut controls {
            control.covered = memory
                .layer_id_at(control.rect.center())
                .is_some_and(|top| {
                    top != control.layer && layer_rank(top.order) >= layer_rank(control.layer.order)
                });
        }
    });
    controls.sort_by(|a, b| {
        layer_rank(a.layer.order)
            .cmp(&layer_rank(b.layer.order))
            .then(a.rect.top().total_cmp(&b.rect.top()))
            .then(a.rect.left().total_cmp(&b.rect.left()))
    });
    Some(controls)
}

/// A layer kind's place from the back.
fn layer_rank(order: Order) -> u8 {
    match order {
        Order::Background => 0,
        Order::Middle => 1,
        Order::Foreground => 2,
        Order::Tooltip => 3,
        Order::Debug => 4,
    }
}

/// `text` as a name is compared: without surrounding white space and one trailing `:`.
fn plain(text: &str) -> &str {
    let text = text.trim();
    text.strip_suffix(':').unwrap_or(text).trim()
}

/// Whether two names are the same control name.
fn same(a: &str, b: &str) -> bool {
    plain(a).to_lowercase() == plain(b).to_lowercase()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn named(name: &str, role: &str, within: &[&str]) -> Named {
        Named {
            name: name.to_owned(),
            role: role.to_owned(),
            rect: Rect::from_min_size(Pos2::new(10.0, 20.0), egui::vec2(40.0, 20.0)),
            layer: LayerId::background(),
            enabled: true,
            focused: false,
            covered: false,
            value: None,
            toggled: None,
            ancestors: within.iter().map(|&name| name.to_owned()).collect(),
        }
    }

    fn target(params: Value) -> Target {
        Target::from_params(&params).unwrap().expect("a target")
    }

    #[test]
    fn a_target_matches_by_name_role_and_enclosing_name() {
        let controls = vec![
            named("Play", "Button", &["Transport"]),
            named("Loop:", "CheckBox", &["Transport"]),
            named("Play", "Button", &["Practice"]),
        ];
        let loop_box = target(json!({"name": " loop "}))
            .find(Some(&controls))
            .unwrap();
        assert_eq!(
            loop_box.role, "CheckBox",
            "case, spaces and the ':' are ignored"
        );
        let missed = target(json!({"name": "Play"}))
            .find(Some(&controls))
            .unwrap_err();
        assert_eq!(missed.code, "ambiguous");
        let practice = target(json!({"name": "Play", "within": "practice"}))
            .find(Some(&controls))
            .unwrap();
        assert_eq!(practice.ancestors, ["Practice"]);
        let second = target(json!({"name": "Play", "index": 1}))
            .find(Some(&controls))
            .unwrap();
        assert_eq!(second, practice);
        let missed = target(json!({"name": "Play", "role": "checkbox"}))
            .find(Some(&controls))
            .unwrap_err();
        assert_eq!(missed.code, "no-control");
        let missed = target(json!({"name": "Play"})).find(None).unwrap_err();
        assert_eq!(missed.code, "no-tree");
    }

    #[test]
    fn a_target_is_checked() {
        assert_eq!(Target::from_params(&json!({"x": 3})).unwrap(), None);
        assert!(Target::from_params(&json!({"name": 3})).is_err());
        assert!(Target::from_params(&json!({"name": "  :"})).is_err());
        assert!(Target::from_params(&json!({"name": "Play", "index": -1})).is_err());
        assert!(Target::from_params(&json!({"name": "Play", "index": 5000})).is_err());
        assert!(Target::from_params(&json!({"name": "x".repeat(300)})).is_err());
    }

    #[test]
    fn a_covered_control_is_not_clicked_and_says_so() {
        let mut control = named("Save", "Button", &[]);
        assert_eq!(control.click_point().unwrap(), Pos2::new(30.0, 30.0));
        control.covered = true;
        assert_eq!(control.click_point().unwrap_err().code, "covered");
        let described = control.describe();
        assert_eq!(described["rect"], json!([10.0, 20.0, 40.0, 20.0]));
        assert_eq!(described["covered"], json!(true));
    }

    /// The real thing: a frame with AccessKit on lists its buttons and checkboxes with
    /// their names, roles, places and states.
    #[test]
    fn a_frame_lists_its_named_controls() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut controls = None;
        // The first pass turns the tree on; the second has it.
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.group(|ui| {
                    let _ = ui.button("Play");
                    let mut on = true;
                    let _ = ui.checkbox(&mut on, "Loop");
                });
                controls = snapshot(ui.ctx());
            });
            // Nothing draws the frame: its textures are dropped on purpose.
            output.textures_delta.clear();
        }
        let controls = controls.expect("a tree");
        let play = target(json!({"name": "Play", "role": "Button"}))
            .find(Some(&controls))
            .expect("the button");
        assert!(play.rect.width() > 0.0 && play.enabled && !play.covered);
        let looping = target(json!({"name": "Loop"}))
            .find(Some(&controls))
            .expect("the box");
        assert_eq!(looping.toggled, Some(json!(true)));
    }
}
