//! A GP7 file's RSE channel strip keeps every parameter but the volume and pan.

use super::channel_strip_xml;

const RAW: &str = "<ChannelStrip version=\"E56\"><Parameters>0.565 0.62 0.565 0.625 0.685 0.5 0.635 0.18 0.575 0 0.5 0.5 0.05 0.5 0.5 0.5</Parameters><Automations><Automation><Type>DSPParam_11</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Visible>false</Visible><Value>0.5</Value></Automation><Automation><Type>DSPParam_12</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Visible>false</Visible><Value>0.05</Value></Automation></Automations></ChannelStrip>";

#[test]
fn an_unchanged_strip_is_written_back_exactly() {
    // The model's volume (round(0.05 * 127) = 6) and pan (64).
    assert_eq!(channel_strip_xml(RAW, 29, false, 6, 64), RAW);
}

#[test]
fn a_generated_strip_uses_guitar_pros_defaults_for_the_program() {
    let base = super::gm_sounds_rse::parameters(25, false);
    let generated = super::rse_parameters(25, false, 127, 64);
    let mut base_values = base.split_whitespace();
    let mut generated_values = generated.split_whitespace();
    for index in 0..9 {
        assert_eq!(base_values.next(), generated_values.next(), "index {index}");
    }
    let values: Vec<&str> = generated.split_whitespace().collect();
    assert_eq!(values.get(11), Some(&"0.504"));
    assert_eq!(values.get(12), Some(&"1.000"));
}

#[test]
fn a_volume_change_keeps_the_other_fourteen_parameters() {
    let changed = channel_strip_xml(RAW, 29, false, 100, 32);
    assert!(
        changed.contains(
            "<Parameters>0.565 0.62 0.565 0.625 0.685 0.5 0.635 0.18 0.575 0 0.5 0.252 0.787"
        ),
        "{changed}"
    );
    assert!(
        changed.contains(
            "<Type>DSPParam_11</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Visible>false</Visible><Value>0.252</Value>"
        ),
        "{changed}"
    );
    assert!(
        changed.contains(
            "<Type>DSPParam_12</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Visible>false</Visible><Value>0.787</Value>"
        ),
        "{changed}"
    );
}
