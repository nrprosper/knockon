use serde::{Deserialize, Serialize};

use crate::Location;

/// What a NestJS project is made of. Lists add up over the pages, and `last` marks the end.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NestPage {
    pub modules: Vec<NestModule>,
    pub routes: Vec<NestRoute>,
    /// What Nest can't create when the app starts.
    pub missing: Vec<MissingProvider>,
    pub last: bool,
}

/// Something with a name that can be opened.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NestName {
    pub name: String,
    /// Nothing when it comes from a library.
    pub location: Option<Location>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NestModule {
    pub name: String,
    pub location: Location,
    pub is_global: bool,
    pub imports: Vec<NestName>,
    pub controllers: Vec<NestName>,
    pub providers: Vec<NestProvider>,
    /// Tokens and modules, by name.
    pub exports: Vec<String>,
    /// Some of it is only known when the app runs.
    pub is_partial: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NestProvider {
    /// What others ask for.
    pub token: String,
    /// The class behind it, or `useFactory` and the like.
    pub implementation: String,
    /// The class, or the place in the module when there is none.
    pub location: Location,
    pub is_exported: bool,
    pub used_by: Vec<NestName>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NestRoute {
    /// `GET`, or `MESSAGE` and `EVENT` for microservices.
    pub method: String,
    /// The whole path, with prefix and version. Unknown parts are shown as `…`.
    pub path: String,
    /// Without the prefix and version that the app adds.
    pub own_path: String,
    pub handler: String,
    pub location: Location,
    /// Nothing when no module has the controller.
    pub module: Option<String>,
    /// Whether an app starts it. True everywhere in a project without an app.
    pub in_app: bool,
    pub guards: Vec<NestGuard>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NestGuard {
    pub name: String,
    pub location: Option<Location>,
    pub level: GuardLevel,
}

/// Where a guard is set. They run in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GuardLevel {
    App,
    Controller,
    Route,
}

/// A class that asks for something its module doesn't have.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingProvider {
    pub class: String,
    pub needs: String,
    pub module: String,
    /// The parameter that asks for it.
    pub location: Location,
}
