//! Looking for a newer Velo, bringing it, and installing it when it suits.

use super::*;
use crate::updates::{Applied, DownloadGate, Downloaded, Progress, Release, UpdateState};

impl WhatsAppApp {
    /// Look for a newer Velo. `asked` is a person pressing the button, who
    /// hears the answer either way; the check Velo makes by itself speaks only
    /// when there is something to install.
    pub fn check_for_updates(&mut self, asked: bool, cx: &mut Context<Self>) {
        if matches!(
            self.update,
            UpdateState::Checking | UpdateState::Installing(_)
        ) {
            return;
        }
        self.update = UpdateState::Checking;
        cx.notify();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let answer = cx.background_spawn(async { crate::updates::check() }).await;
            let _ = entity.update(cx, |app, cx| {
                app.update = match answer {
                    Ok(Some(release)) => {
                        // Preferences can change while the network check is in flight.
                        let settings = crate::labs::current();
                        if !asked && !settings.no_update_checks && !settings.manual_updates {
                            app.update = UpdateState::Available(release);
                            app.download_update(false, cx);
                            return;
                        }
                        app.notify_user(
                            crate::tr!(version_available, release.version),
                            notices::Tone::Info,
                            cx,
                        );
                        UpdateState::Available(release)
                    }
                    Ok(None) => {
                        if asked {
                            app.notify_user(
                                crate::tr!(latest_version, env!("CARGO_PKG_VERSION")),
                                notices::Tone::Info,
                                cx,
                            );
                        }
                        UpdateState::UpToDate
                    }
                    Err(error) => {
                        if asked {
                            app.notify_user(
                                crate::tr!(update_check_failed, error),
                                notices::Tone::Problem,
                                cx,
                            );
                        }
                        crate::improve::note(crate::improve::Trouble::UpdateFailed);
                        UpdateState::Failed(error)
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Stop the download, keeping what has arrived. Starting it again carries
    /// on from there.
    pub fn pause_update(&mut self, cx: &mut Context<Self>) {
        if let Some((release, gate)) = &self.update_download
            && gate.claim()
        {
            self.update = UpdateState::Available(release.clone());
            self.update_download = None;
            crate::platform::taskbar::progress(None);
            self.notify_user(crate::tr!(UpdatePaused), notices::Tone::Info, cx);
            cx.notify();
        }
    }

    /// Install the newer Velo, fetching it first where that is still to do.
    pub fn install_update(&mut self, cx: &mut Context<Self>) {
        match &self.update {
            UpdateState::Available(_) => self.download_update(true, cx),
            UpdateState::Ready(downloaded) => {
                let downloaded = downloaded.clone();
                self.apply_update(downloaded, cx);
            }
            _ => {}
        }
    }

    fn download_update(&mut self, then_install: bool, cx: &mut Context<Self>) {
        let Some(release) = self.update.available().cloned() else {
            return;
        };
        let progress = Progress {
            version: release.version.clone(),
            ..Default::default()
        };
        let gate = DownloadGate::default();
        self.update_download = Some((release.clone(), gate.clone()));
        let (sender, mut receiver) = tokio::sync::watch::channel(progress.clone());
        crate::platform::taskbar::progress(Some(&progress));
        self.update = UpdateState::Installing(progress);
        cx.notify();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let wanted = release.clone();
            let worker = gate.clone();
            let task = cx
                .background_spawn(async move { crate::updates::download(&wanted, worker, sender) });
            // A paused request may finish a blocking read after a retry starts.
            let current = |app: &Self| {
                app.update_download
                    .as_ref()
                    .is_some_and(|(_, active)| active.same_download(&gate))
            };
            while receiver.changed().await.is_ok() {
                let progress = receiver.borrow_and_update().clone();
                let _ = entity.update(cx, |app, cx| {
                    if current(app) {
                        crate::platform::taskbar::progress(Some(&progress));
                        app.update = UpdateState::Installing(progress);
                        cx.notify();
                    }
                });
            }
            let result = task.await;
            let _ = entity.update(cx, |app, cx| {
                if !current(app) {
                    return;
                }
                app.update_download = None;
                crate::platform::taskbar::progress(None);
                app.update_arrived(release, result, then_install, cx);
            });
        })
        .detach();
    }

    fn update_arrived(
        &mut self,
        release: Release,
        result: Result<Downloaded, String>,
        then_install: bool,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(downloaded) => {
                let version = downloaded.release.version.clone();
                self.update = UpdateState::Ready(downloaded.clone());
                if then_install {
                    self.apply_update(downloaded, cx);
                } else if !crate::labs::current().manual_updates
                    && crate::updates::installs_by_itself()
                {
                    self.notify_user(
                        crate::tr!(update_when_closed, version),
                        notices::Tone::Info,
                        cx,
                    );
                } else {
                    self.notify_user(crate::tr!(update_ready, version), notices::Tone::Info, cx);
                }
            }
            Err(error) => {
                self.notify_user(
                    crate::tr!(update_not_installed, error),
                    notices::Tone::Problem,
                    cx,
                );
                self.update = UpdateState::Available(release);
            }
        }
        cx.notify();
    }

    /// The window is closing: a waiting update goes in now, when nobody is
    /// looking at Velo. Not under a call, which outlives the window.
    pub fn install_update_on_close(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Ready(downloaded) = &self.update else {
            return;
        };
        if crate::labs::current().manual_updates || !crate::updates::installs_by_itself() {
            return;
        }
        let downloaded = downloaded.clone();
        let calls = self.call_state(cx);
        if calls.stage().is_some() || calls.waiting().is_some() {
            return;
        }
        if let Err(error) = crate::updates::install_after_close(&downloaded) {
            log::warn!("the update was not installed: {error}");
        }
    }

    /// Hand a checked download to whatever installs it. Never under a call:
    /// the installer closes Velo, and the call with it.
    fn apply_update(&mut self, downloaded: Downloaded, cx: &mut Context<Self>) {
        let calls = self.call_state(cx);
        if calls.stage().is_some() || calls.waiting().is_some() {
            self.notify_user(crate::tr!(UpdateAfterCall), notices::Tone::Info, cx);
            return;
        }
        // What is half written comes back with the new version.
        self.save_drafts_now(cx);
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let version = downloaded.release.version.clone();
            let release = downloaded.release.clone();
            let result = cx
                .background_spawn(async move { crate::updates::install(&downloaded) })
                .await;
            let _ = entity.update(cx, |app, cx| {
                match result {
                    Ok(Applied::Installed) => {
                        app.notify_user(
                            crate::tr!(update_installed, version),
                            notices::Tone::Info,
                            cx,
                        );
                        app.update = UpdateState::Installed(version);
                    }
                    Ok(Applied::HandedOver) => {
                        app.notify_user(crate::tr!(UpdateHandedOver), notices::Tone::Info, cx);
                        // The installer closes this window next, which must not
                        // start a second one.
                        app.update = UpdateState::Available(release);
                    }
                    Err(error) => {
                        app.notify_user(
                            crate::tr!(update_not_installed, error),
                            notices::Tone::Problem,
                            cx,
                        );
                        app.update = UpdateState::Available(release);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
