#![allow(
    dead_code,
    non_camel_case_types,
    non_snake_case,
    clippy::type_complexity
)]
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub enum About {
    Subject(messenger::Subject),
    Outside,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub struct PostRoot_Data {
    pub channel: messenger::Channel,
    pub subject: messenger::Subject,
    pub content: messenger::Content,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub struct PostInThread_Data {
    pub channel: messenger::Channel,
    pub thread_id: messenger::ThreadId,
    pub content: messenger::Content,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub struct Deliver_Data {
    pub flow_client_path: messenger::FlowClientPath,
    pub address: flow::Address,
    pub about: About,
    pub text: messenger::Text,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub struct PostUnreadable_Data {
    pub channel: messenger::Channel,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub enum Emission {
    PostRoot(PostRoot_Data),
    PostInThread(PostInThread_Data),
    Deliver(Deliver_Data),
    PostUnreadable(PostUnreadable_Data),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub enum Rooting_Data {
    Rooted(messenger::ThreadId),
    Unrooted(messenger::MatrixFailure),
    Unobserved(nexus::Unobserved),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub enum Posting_Data {
    Posted(messenger::EventId),
    Unposted(messenger::MatrixFailure),
    Unobserved(nexus::Unobserved),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub enum Delivery_Data {
    Delivered,
    Undelivered(messenger::FlowFailure),
    Unobserved(nexus::Unobserved),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub enum Announcing_Data {
    Posted(messenger::EventId),
    Unposted(messenger::MatrixFailure),
    Unobserved(nexus::Unobserved),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "datom", derive(datom_codec::Datomizable, datom_codec::Composing))]
pub enum Outcome {
    Rooting(Rooting_Data),
    Posting(Posting_Data),
    Delivery(Delivery_Data),
    Announcing(Announcing_Data),
}
#[rustfmt::skip]
pub trait Emitted {
    type Outcome;
}
#[rustfmt::skip]
pub trait Emittable<Translator>: Emitted {
    fn emit(&self, translator: &Translator) -> Self::Outcome;
}
#[rustfmt::skip]
impl Emitted for PostRoot_Data {
    type Outcome = Rooting_Data;
}
#[rustfmt::skip]
impl Emitted for PostInThread_Data {
    type Outcome = Posting_Data;
}
#[rustfmt::skip]
impl Emitted for Deliver_Data {
    type Outcome = Delivery_Data;
}
#[rustfmt::skip]
impl Emitted for PostUnreadable_Data {
    type Outcome = Announcing_Data;
}
