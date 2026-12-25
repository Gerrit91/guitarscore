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
        let gradual = points
            .iter()
            .any(|(bar, point)| is_start(*bar, point) && point.target == old.target);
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

/// The points of the master `effect` for `target` that are heard, with their bars, in the
/// song's order. The master volume and pan have parameters of their own.
pub(crate) fn master_points(
    effect: &MasterEffectInfo,
    target: MixTarget,
) -> Vec<(usize, MixPoint)> {
    let parameter = match target {
        MixTarget::Volume => "DSPParam_00",
        MixTarget::Pan => "DSPParam_01",
    };
    let bypassed = effect.bypassed_automations.as_deref().unwrap_or_default();
    if effect.by_pass || is_listed(bypassed, parameter) {
        return Vec::new();
    }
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
