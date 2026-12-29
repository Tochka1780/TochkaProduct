#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_BYTES: &[u8] = include_bytes!("../../target/release/TochkaProduct.exe");
const DEFAULT_CFG_BYTES: &[u8] = include_bytes!("../config.default.json");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn default_install_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("TochkaProduct")
    } else {
        PathBuf::from(r"C:\TochkaProduct")
    }
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

fn run_ps_hidden(script: &str) -> Result<(), String> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|e| format!("PowerShell error: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn perform_install(
    install_dir: &Path,
    create_desktop: bool,
    create_start_menu: bool,
) -> Result<PathBuf, String> {
    let dir_str = install_dir.to_string_lossy();
    let trimmed = dir_str.trim();
    if trimmed.is_empty() || trimmed.len() <= 3 || install_dir.parent().is_none() {
        return Err("Укажите конкретную подпапку для установки (например, %LOCALAPPDATA%\\TochkaProduct).".into());
    }

    // Stop running instance if present
    let _ = run_ps_hidden("Get-Process -Name 'TochkaProduct' -ErrorAction SilentlyContinue | Stop-Process -Force");
    std::thread::sleep(std::time::Duration::from_millis(250));

    fs::create_dir_all(install_dir)
        .map_err(|e| format!("Не удалось создать папку {}: {e}", install_dir.display()))?;

    let exe_path = install_dir.join("TochkaProduct.exe");
    fs::write(&exe_path, APP_BYTES)
        .map_err(|e| format!("Не удалось записать {}: {e}", exe_path.display()))?;

    let cfg_path = install_dir.join("config.json");
    let needs_default_cfg = if !cfg_path.exists() {
        true
    } else if let Ok(existing) = fs::read_to_string(&cfg_path) {
        let has_secret = existing.contains("\"client_secret\"");
        let has_token = existing.contains("\"exbo_token\"") && !existing.contains("\"exbo_token\": \"\"");
        !has_secret && !has_token
    } else {
        true
    };
    if needs_default_cfg {
        fs::write(&cfg_path, DEFAULT_CFG_BYTES)
            .map_err(|e| format!("Не удалось записать {}: {e}", cfg_path.display()))?;
    }

    let install_esc = ps_escape(&install_dir.to_string_lossy());
    let exe_esc = ps_escape(&exe_path.to_string_lossy());

    let uninstall_ps1 = format!(
        "$ErrorActionPreference = 'SilentlyContinue'\r\n\
         Get-Process -Name 'TochkaProduct' -ErrorAction SilentlyContinue | Stop-Process -Force\r\n\
         Start-Sleep -Milliseconds 300\r\n\
         $desktopLnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'TochkaProduct.lnk'\r\n\
         $startDir = Join-Path ([Environment]::GetFolderPath('Programs')) 'TochkaProduct'\r\n\
         Remove-Item -LiteralPath $desktopLnk -Force\r\n\
         Remove-Item -LiteralPath $startDir -Recurse -Force\r\n\
         Remove-Item -LiteralPath 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TochkaProduct' -Force\r\n\
         $target = '{install_esc}'\r\n\
         if ((Test-Path -LiteralPath $target) -and (Test-Path -LiteralPath (Join-Path $target 'TochkaProduct.exe'))) {{\r\n\
             Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile','-NonInteractive','-WindowStyle','Hidden','-Command','Start-Sleep -Seconds 2; Remove-Item -LiteralPath $args[0] -Recurse -Force',$target -WindowStyle Hidden\r\n\
         }}\r\n"
    );
    fs::write(install_dir.join("uninstall.ps1"), uninstall_ps1)
        .map_err(|e| format!("Ошибка записи uninstall.ps1: {e}"))?;

    let uninstall_cmd =
        "@echo off\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0uninstall.ps1\"\r\n";
    fs::write(install_dir.join("uninstall.cmd"), uninstall_cmd)
        .map_err(|e| format!("Ошибка записи uninstall.cmd: {e}"))?;

    let desktop_flag = if create_desktop { "$true" } else { "$false" };
    let start_flag = if create_start_menu { "$true" } else { "$false" };
    let setup_ps = format!(
        "$ErrorActionPreference = 'Stop'\r\n\
         $wsh = New-Object -ComObject WScript.Shell\r\n\
         if ({desktop_flag}) {{\r\n\
             $lnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'TochkaProduct.lnk'\r\n\
             $s = $wsh.CreateShortcut($lnk)\r\n\
             $s.TargetPath = '{exe_esc}'\r\n\
             $s.WorkingDirectory = '{install_esc}'\r\n\
             $s.Description = 'TochkaProduct Auction Monitor'\r\n\
             $s.Save()\r\n\
         }}\r\n\
         if ({start_flag}) {{\r\n\
             $dir = Join-Path ([Environment]::GetFolderPath('Programs')) 'TochkaProduct'\r\n\
             New-Item -ItemType Directory -Path $dir -Force | Out-Null\r\n\
             $s = $wsh.CreateShortcut((Join-Path $dir 'TochkaProduct.lnk'))\r\n\
             $s.TargetPath = '{exe_esc}'\r\n\
             $s.WorkingDirectory = '{install_esc}'\r\n\
             $s.Description = 'TochkaProduct Auction Monitor'\r\n\
             $s.Save()\r\n\
         }}\r\n\
         $reg = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TochkaProduct'\r\n\
         New-Item -Path $reg -Force | Out-Null\r\n\
         Set-ItemProperty -Path $reg -Name 'DisplayName' -Value 'TochkaProduct'\r\n\
         Set-ItemProperty -Path $reg -Name 'DisplayVersion' -Value '0.1.0'\r\n\
         Set-ItemProperty -Path $reg -Name 'Publisher' -Value 'TochkaProduct'\r\n\
         Set-ItemProperty -Path $reg -Name 'InstallLocation' -Value '{install_esc}'\r\n\
         Set-ItemProperty -Path $reg -Name 'DisplayIcon' -Value '{exe_esc}'\r\n\
         Set-ItemProperty -Path $reg -Name 'UninstallString' -Value 'cmd.exe /c \"{install_esc}\\uninstall.cmd\"'\r\n\
         Set-ItemProperty -Path $reg -Name 'NoModify' -Value 1 -Type DWord\r\n\
         Set-ItemProperty -Path $reg -Name 'NoRepair' -Value 1 -Type DWord\r\n"
    );
    run_ps_hidden(&setup_ps)?;
    Ok(exe_path)
}

struct InstallerApp {
    install_dir: String,
    create_desktop: bool,
    create_start_menu: bool,
    launch_after: bool,
    done_exe: Option<PathBuf>,
    error: Option<String>,
}

impl Default for InstallerApp {
    fn default() -> Self {
        Self {
            install_dir: default_install_dir().to_string_lossy().into_owned(),
            create_desktop: true,
            create_start_menu: true,
            launch_after: true,
            done_exe: None,
            error: None,
        }
    }
}

impl eframe::App for InstallerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = egui::Color32::from_rgb(25, 25, 23);
        ctx.set_style(style);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("Установка TochkaProduct")
                    .size(21.0)
                    .strong()
                    .color(egui::Color32::from_rgb(232, 237, 245)),
            );
            ui.label(
                egui::RichText::new("Монитор аукциона STALCRAFT · v0.1.0")
                    .size(12.5)
                    .color(egui::Color32::from_rgb(130, 142, 160)),
            );
            ui.add_space(14.0);

            if let Some(exe) = &self.done_exe {
                ui.colored_label(
                    egui::Color32::from_rgb(127, 176, 105),
                    "Установка успешно завершена!",
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("Путь: {}", exe.display()))
                        .size(12.5)
                        .color(egui::Color32::from_rgb(180, 190, 205)),
                );
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    let btn = egui::Button::new(
                        egui::RichText::new("Готово")
                            .size(14.0)
                            .strong()
                            .color(egui::Color32::from_rgb(253, 252, 251)),
                    )
                    .fill(egui::Color32::from_rgb(217, 119, 87))
                    .rounding(egui::Rounding::same(8.0))
                    .min_size(egui::vec2(120.0, 34.0));
                    if ui.add(btn).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                return;
            }

            ui.label(
                egui::RichText::new("Папка установки:")
                    .size(13.0)
                    .color(egui::Color32::from_rgb(180, 190, 205)),
            );
            ui.add_space(4.0);
            ui.add_sized(
                [ui.available_width(), 30.0],
                egui::TextEdit::singleline(&mut self.install_dir)
                    .margin(egui::Margin::symmetric(10.0, 6.0)),
            );
            ui.add_space(10.0);

            ui.checkbox(&mut self.create_desktop, "Создать ярлык на Рабочем столе");
            ui.checkbox(&mut self.create_start_menu, "Создать ярлык в меню Пуск");
            ui.checkbox(&mut self.launch_after, "Запустить TochkaProduct после установки");

            if let Some(err) = &self.error {
                ui.add_space(8.0);
                ui.colored_label(egui::Color32::from_rgb(248, 113, 113), err);
            }

            ui.add_space(16.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let install_btn = egui::Button::new(
                    egui::RichText::new("Установить")
                        .size(14.0)
                        .strong()
                        .color(egui::Color32::from_rgb(253, 252, 251)),
                )
                .fill(egui::Color32::from_rgb(217, 119, 87))
                .rounding(egui::Rounding::same(8.0))
                .min_size(egui::vec2(132.0, 34.0));

                if ui.add(install_btn).clicked() {
                    let dir = PathBuf::from(self.install_dir.trim());
                    match perform_install(&dir, self.create_desktop, self.create_start_menu) {
                        Ok(exe) => {
                            if self.launch_after {
                                let _ = Command::new(&exe).current_dir(&dir).spawn();
                            }
                            self.error = None;
                            self.done_exe = Some(exe);
                        }
                        Err(e) => self.error = Some(e),
                    }
                }

                if ui
                    .add(
                        egui::Button::new("Отмена")
                            .rounding(egui::Rounding::same(8.0))
                            .min_size(egui::vec2(90.0, 34.0)),
                    )
                    .clicked()
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 300.0])
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native(
        "Установка TochkaProduct",
        options,
        Box::new(|_cc| Ok(Box::new(InstallerApp::default()))),
    )
}
