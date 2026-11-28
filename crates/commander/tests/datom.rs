//! The datoms the one-shot command reads: an Open and every Configure Setting.

use communication_commander::OneShot;
use flow::{Address, Aspect, Model, Topic};
use messenger_core::{
    CommanderPath, Content, FlowClientPath, Homeserver, LivingUserId, RoomId, Setting, Subject,
    Text,
    meta_signal_schema::Input as MetaInput,
    signal::{Input, Open_Data},
};

fn address(aspect: Aspect, topic: &str, model: Model) -> Address {
    Address {
        aspect,
        topic: Topic(topic.into()),
        model,
    }
}

#[test]
fn an_open_is_decoded() {
    let input: Input = OneShot::read(
        "Open.{ { Mind core Sol } «The reset rule» Text.«Reset.2 is published; \"one\" question.» }",
    )
    .unwrap();
    assert_eq!(
        input,
        Input::Open(Open_Data {
            address: address(Aspect::Mind, "core", Model::Sol),
            subject: Subject("The reset rule".into()),
            content: Content::Text(Text("Reset.2 is published; \"one\" question.".into())),
        })
    );
    // The written text is the datom's canonical form, which reads back as the same value.
    let written = OneShot::write(&input);
    assert_eq!(OneShot::read::<Input>(&written).unwrap(), input, "{written}");
}

#[test]
fn each_configure_setting_is_decoded() {
    let cases = [
        ("Configure.Homeserver.«https://matrix.org»", Setting::Homeserver(Homeserver("https://matrix.org".into()))),
        ("Configure.RoomId.«#athena-communication-nexus:matrix.org»", Setting::RoomId(RoomId("#athena-communication-nexus:matrix.org".into()))),
        ("Configure.LivingUserId.«@li:matrix.org»", Setting::LivingUserId(LivingUserId("@li:matrix.org".into()))),
        ("Configure.CommanderPath.«/run/current-system/sw/bin/matrix-commander»", Setting::CommanderPath(CommanderPath("/run/current-system/sw/bin/matrix-commander".into()))),
        ("Configure.Communicator.{ Psyche core Fable }", Setting::Communicator(address(Aspect::Psyche, "core", Model::Fable))),
        ("Configure.FlowClientPath.«/run/current-system/sw/bin/flow»", Setting::FlowClientPath(FlowClientPath("/run/current-system/sw/bin/flow".into()))),
    ];
    for (text, setting) in cases {
        let input: MetaInput = OneShot::read(text).unwrap_or_else(|fault| panic!("{text}: {fault}"));
        assert_eq!(input, MetaInput::Configure(setting), "{text}");
        let written = OneShot::write(&input);
        assert_eq!(OneShot::read::<MetaInput>(&written).unwrap(), input, "{written}");
    }
    assert_eq!(OneShot::read::<MetaInput>("Observe").unwrap(), MetaInput::Observe);
}

#[test]
fn a_datom_that_does_not_read_is_a_fault() {
    assert!(OneShot::read::<MetaInput>("Configure.Nothing.«x»").is_err());
    assert!(OneShot::read::<Input>("Open.{ }").is_err());
}
