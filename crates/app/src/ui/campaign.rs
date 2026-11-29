//! Grand Campaign screen (strategic map). Owned by the campaign module.
//!
//! Contract with the client:
//! * `CampaignScreen::new(defs, setup)` starts a new campaign; `CampaignScreen::load(..)` resumes one.
//! * `show(ctx, defs)` draws the screen every frame and may return an action.
//! * When a battle started via `CampaignAction::StartBattle` ends, the client calls
//!   `battle_finished(winning_team, human_team)` and shows the campaign again.

use sovereign_sim::prelude::*;

pub enum CampaignAction {
    /// Launch a real-time battle with this setup; the human plays `viewer`.
    StartBattle { setup: MatchSetup, viewer: PlayerId },
    ExitToMenu,
}

#[derive(Default)]
pub struct CampaignScreen {}

impl CampaignScreen {
    pub fn new(_defs: &Defs, _seed: u64) -> CampaignScreen {
        CampaignScreen {}
    }

    pub fn show(&mut self, ctx: &egui::Context, _defs: &Defs) -> Option<CampaignAction> {
        let mut action = None;
        egui::Window::new("Grand Campaign").show(ctx, |ui| {
            ui.label("Coming soon.");
            if ui.button("Back").clicked() {
                action = Some(CampaignAction::ExitToMenu);
            }
        });
        action
    }

    /// Report a finished battle. `winning_team` is from `Outcome`; `human_team` is the viewer's team.
    pub fn battle_finished(&mut self, _winning_team: Option<u8>, _human_team: u8) {}

    pub fn save_string(&self) -> Option<String> {
        None
    }
}
