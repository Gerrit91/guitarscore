//! GuitarScore addition: the volume and pan automations of a GP7 channel strip as
//! [`MixPoint`]s, and points written back as automations.

use crate::model::{MasterAutomation, MasterEffectInfo, MixPoint, MixTarget};
use std::ops::Range;

/// The strip parameter Guitar Pro automates for `target`.
fn parameter(target: MixTarget) -> &'static str {
    match target {
        MixTarget::Volume => "DSPParam_12",
        MixTarget::Pan => "DSPParam_11",
    }
}

/// Where the `<Automation>` elements of `strip` are.
fn automations(strip: &str) -> Vec<Range<usize>> {
    const END: &str = "</Automation>";
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = find(strip, from, "<Automation>") {
        let Some(end) = find(strip, start, END).map(|end| end.saturating_add(END.len())) else {
            break;
        };
        found.push(start..end);
        from = end;
    }
    found
}

fn find(text: &str, from: usize, what: &str) -> Option<usize> {
    let at = text.get(from..)?.find(what)?;
    Some(from.saturating_add(at))
}

/// Where the text of the first `<name>` in `xml` is.
fn element(xml: &str, name: &str) -> Option<Range<usize>> {
    let open = format!("<{name}>");
    let start = find(xml, 0, &open)?.saturating_add(open.len());
    Some(start..find(xml, start, &format!("</{name}>"))?)
}

/// The volume or pan automation in `xml`, with its bar.
fn point(xml: &str) -> Option<(usize, MixPoint)> {
    let text = |name| Some(xml.get(element(xml, name)?)?.trim());
    let kind = text("Type")?;
    let target = [MixTarget::Volume, MixTarget::Pan]
        .into_iter()
        .find(|&target| parameter(target) == kind)?;
    // A value may have a second number (its curve), as a tempo has.
    let value: f32 = text("Value")?.split_whitespace().next()?.parse().ok()?;
    let position: f32 = text("Position").map_or(Some(0.0), |text| text.parse().ok())?;
    if !value.is_finite() || !position.is_finite() {
        return None;
    }
    let point = MixPoint {
        position,
        target,
        value,
        gradual: text("Linear") == Some("true"),
    };
    Some((text("Bar")?.parse().ok()?, point.clamped()))
}

/// Whether `point` is the song's very start: the mixer's own value, which is a point only
/// when the value moves gradually from there.
fn is_start(bar: usize, point: &MixPoint) -> bool {
    bar == 0 && point.position <= 0.0
}

/// The points in a channel strip's automations, with their bars, in the song's order.
pub(crate) fn points_of(strip: &str) -> Vec<(usize, MixPoint)> {
    let points = automations(strip).into_iter();
    in_order(points.filter_map(|range| point(strip.get(range)?)))
}

/// `points` without the song's start, sorted.
fn in_order(points: impl Iterator<Item = (usize, MixPoint)>) -> Vec<(usize, MixPoint)> {
    let mut points: Vec<(usize, MixPoint)> = points
        .filter(|(bar, point)| point.gradual || !is_start(*bar, point))
        .collect();
    points.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.order(&b.1)));
    points
}

/// `strip` for comparing: without its volume, its pan, their automations and the ones
/// switched off. The track has those itself, and a save writes them into the strip.
pub fn without_mixer(strip: &str) -> String {
    let mut out = strip.to_owned();
    for range in automations(&out).into_iter().rev() {
        let own = out.get(range.clone()).and_then(|xml| {
            let kind = xml.get(element(xml, "Type")?)?.trim();
            let mut mixer = [MixTarget::Volume, MixTarget::Pan].into_iter();
            Some(mixer.any(|target| parameter(target) == kind))
        });
        if own == Some(true) {
            out.replace_range(range, "");
        }
    }
    if let Some(range) = element(&out, "Parameters") {
        let numbers = out.get(range.clone()).unwrap_or_default();
        let kept: Vec<&str> = numbers
            .split_whitespace()
            .enumerate()
            .map(|(index, number)| {
                if matches!(index, 11 | 12) {
                    "-"
                } else {
                    number
                }
            })
            .collect();
        out.replace_range(range, &kept.join(" "));
    }
    if let Some(range) = element(&out, "ByPassedAutomations") {
        out.replace_range(range, "");
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `strip` with the automations of `points`. One that has them already stays as it is, so a
/// GP7 file's own strip is written back untouched.
pub(crate) fn with_points(mut strip: String, points: &[(usize, MixPoint)]) -> String {
    if points_of(&strip) == points {
        return strip;
    }
    // From the end, so the places before stay right.
    for range in automations(&strip).into_iter().rev() {
        let Some((bar, old)) = strip.get(range.clone()).and_then(point) else {
            continue;
        };
        if !is_start(bar, &old) {
            strip.replace_range(range, "");
            continue;
        }
        let gradual = points.iter().any(|(bar, point)| {
            is_start(*bar, point) && point.target == old.target && point.gradual
        });
        if let Some(linear) = strip
            .get(range.clone())
            .and_then(|xml| element(xml, "Linear"))
        {
            let place =
                range.start.saturating_add(linear.start)..range.start.saturating_add(linear.end);
            strip.replace_range(place, if gradual { "true" } else { "false" });
        }
    }
    let new: String = points
        .iter()
        .filter(|(bar, point)| !is_start(*bar, point))
        .map(|(bar, point)| {
            format!(
                "<Automation><Type>{}</Type><Linear>{}</Linear><Bar>{bar}</Bar>\
                 <Position>{}</Position><Visible>true</Visible><Value>{}</Value></Automation>",
                parameter(point.target),
                point.gradual,
                point.position,
                point.value
            )
        })
        .collect();
    if let Some(end) = strip.rfind("</Automations>") {
        strip.insert_str(end, &new);
    }
    strip
}

/// `strip` with `bypassed` as its `<ByPassedAutomations>`. One that says so already stays as
/// it is.
pub(crate) fn with_bypassed(mut strip: String, bypassed: Option<&str>) -> String {
    const NAME: &str = "ByPassedAutomations";
    let list = bypassed.map(str::trim).filter(|list| !list.is_empty());
    let known = element(&strip, NAME);
    let text = known.clone().and_then(|text| strip.get(text));
    if text.map(str::trim).filter(|text| !text.is_empty()) == list {
        return strip;
    }
    let list = list.unwrap_or_default();
    if let Some(text) = known {
        strip.replace_range(text, list);
        return strip;
    }
    // It comes after the automations, as Guitar Pro writes it.
    let strip = strip.replace(&format!("<{NAME}/>"), "");
    let element = format!("<{NAME}>{list}</{NAME}>");
    strip.replacen("</ChannelStrip>", &format!("{element}</ChannelStrip>"), 1)
}

/// `bypassed` with the automation of `target` switched on or off; every other name stays.
pub(crate) fn switched(bypassed: Option<&str>, target: MixTarget, on: bool) -> Option<String> {
    switched_name(bypassed, parameter(target), on)
}

fn switched_name(bypassed: Option<&str>, parameter: &str, on: bool) -> Option<String> {
    let known = bypassed.unwrap_or_default();
    let names = known.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    let others = names.filter(|name| !name.is_empty() && *name != parameter);
    let own = (!on).then_some(parameter);
    let list: Vec<&str> = others.chain(own).collect();
    (!list.is_empty()).then(|| list.join(" "))
}

/// Whether Guitar Pro has the automation of `target` switched off, as the strip's
/// `<ByPassedAutomations>` say.
pub(crate) fn is_bypassed(bypassed: &str, target: MixTarget) -> bool {
    is_listed(bypassed, parameter(target))
}

/// Whether `bypassed`, the text of a `<ByPassedAutomations>`, names `parameter`.
fn is_listed(bypassed: &str, parameter: &str) -> bool {
    let mut names = bypassed.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    names.any(|name| name == parameter)
}

/// The master's volume and pan have parameters of their own.
fn master_parameter(target: MixTarget) -> &'static str {
    match target {
        MixTarget::Volume => "DSPParam_00",
        MixTarget::Pan => "DSPParam_01",
    }
}

/// Points closer together than this (a share of the bar) are the same one.
const SAME_PLACE: f32 = 6e-4;

impl MasterEffectInfo {
    /// Whether the changes of `target` are heard.
    pub(crate) fn plays(&self, target: MixTarget) -> bool {
        let bypassed = self.bypassed_automations.as_deref().unwrap_or_default();
        !self.by_pass && !is_listed(bypassed, master_parameter(target))
    }

    pub(crate) fn switch(&mut self, target: MixTarget, on: bool) {
        if on && self.by_pass {
            // The whole effect was off: the other one stays off.
            self.by_pass = false;
            let other = match target {
                MixTarget::Volume => MixTarget::Pan,
                MixTarget::Pan => MixTarget::Volume,
            };
            self.switch(other, false);
        }
        let known = self.bypassed_automations.as_deref();
        self.bypassed_automations = switched_name(known, master_parameter(target), on);
    }

    fn is_at(automation: &MasterAutomation, bar: i32, target: MixTarget, position: f32) -> bool {
        automation.automation_type == master_parameter(target)
            && automation.bar == bar
            && (automation.position - position).abs() < SAME_PLACE
    }

    /// Removes the point there; the song's start keeps its value and is sudden.
    pub(crate) fn remove(&mut self, bar: i32, target: MixTarget, position: f32) {
        if bar == 0 && position < SAME_PLACE {
            let mut points = self.automations.iter_mut();
            if let Some(start) = points.find(|a| Self::is_at(a, bar, target, position)) {
                start.linear = false;
            }
            return;
        }
        self.automations
            .retain(|automation| !Self::is_at(automation, bar, target, position));
    }

    /// Removes every point of `target`.
    pub(crate) fn clear(&mut self, target: MixTarget) {
        self.automations
            .retain(|automation| automation.automation_type != master_parameter(target));
    }

    /// Sets `point`; `start` is the master's own value, which the song starts with.
    pub(crate) fn set(&mut self, bar: i32, point: &MixPoint, start: f32) {
        let automation = |bar, position, value: f32, linear| MasterAutomation {
            automation_type: master_parameter(point.target).to_owned(),
            linear,
            bar,
            position,
            visible: true,
            text: None,
            value: value.to_string(),
        };
        // Guitar Pro has one at the song's start whenever there are any.
        let mut known = self.automations.iter();
        if !known.any(|a| Self::is_at(a, 0, point.target, 0.0)) {
            self.automations.push(automation(0, 0.0, start, false));
        }
        let mut known = self.automations.iter_mut();
        match known.find(|a| Self::is_at(a, bar, point.target, point.position)) {
            // One replaced keeps its exact place; the start keeps its value.
            Some(known) => {
                known.linear = point.gradual;
                if bar > 0 || point.position >= SAME_PLACE {
                    known.value = point.value.to_string();
                }
            }
            None => {
                self.automations
                    .push(automation(bar, point.position, point.value, point.gradual))
            }
        }
        self.automations.sort_by(|a, b| {
            let bars = a.bar.cmp(&b.bar);
            bars.then_with(|| a.position.total_cmp(&b.position))
        });
    }
}

/// The points of the master `effect` for `target`, heard or not, with their bars, in the
/// song's order.
pub(crate) fn master_points(
    effect: &MasterEffectInfo,
    target: MixTarget,
) -> Vec<(usize, MixPoint)> {
    let parameter = master_parameter(target);
    let point = |automation: &MasterAutomation| {
        let value = automation.value.split_whitespace().next()?;
        let value: f32 = value.parse().ok().filter(|value: &f32| value.is_finite())?;
        let point = MixPoint {
            position: Some(automation.position).filter(|position| position.is_finite())?,
            target,
            value,
            gradual: automation.linear,
        };
        Some((usize::try_from(automation.bar).ok()?, point.clamped()))
    };
    let own = effect.automations.iter();
    let own = own.filter(|automation| automation.automation_type == parameter);
    in_order(own.filter_map(point))
}
