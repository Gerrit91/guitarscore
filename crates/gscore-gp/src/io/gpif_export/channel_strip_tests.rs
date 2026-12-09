//! A GP7 file's RSE channel strip keeps every parameter but the volume and pan.

use super::channel_strip_xml;

const RAW: &str = "<ChannelStrip version=\"E56\"><Parameters>0.565 0.62 0.565 0.625 0.685 0.5 0.635 0.18 0.575 0 0.5 0.5 0.05 0.5 0.5 0.5</Parameters><Automations><Automation><Type>DSPParam_11</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Visible>false</Visible><Value>0.5</Value></Automation><Automation><Type>DSPParam_12</Type><Linear>false</Linear><Bar>0</Bar><Position>0</Position><Visible>false</Visible><Value>0.05</Value></Automation></Automations></ChannelStrip>";

#[test]
fn an_unchanged_strip_is_written_back_exactly() {
    // The model's volume (round(0.05 * 127) = 6) and pan (64).
    assert_eq!(channel_strip_xml(RAW, 6, 64), RAW);
}

#[test]
fn a_volume_change_keeps_the_other_fourteen_parameters() {
    let changed = channel_strip_xml(RAW, 100, 32);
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
