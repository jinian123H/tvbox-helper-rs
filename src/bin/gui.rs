#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::future::Future;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use egui::{
    Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout,
    Margin, RichText, Stroke, TextStyle,
};
use reqwest::Client;
use serde_json::Value;

use tvbox_helper::bundle;
use tvbox_helper::config::{Config, ConfigStore};
use tvbox_helper::discover::ScanResult;
use tvbox_helper::upload::ActionResult;

const BG: Color32 = Color32::from_rgb(243, 245, 249);
const CARD: Color32 = Color32::from_rgb(255, 255, 255);
const FIELD_BG: Color32 = Color32::from_rgb(248, 250, 252);
const BORDER: Color32 = Color32::from_rgb(226, 232, 240);
const TEXT: Color32 = Color32::from_rgb(15, 23, 42);
const MUTED: Color32 = Color32::from_rgb(100, 116, 139);
const PRIMARY: Color32 = Color32::from_rgb(37, 99, 235);
const PRIMARY_SOFT: Color32 = Color32::from_rgb(219, 234, 254);
const SUCCESS: Color32 = Color32::from_rgb(22, 163, 74);
const SUCCESS_SOFT: Color32 = Color32::from_rgb(220, 252, 231);
const DANGER: Color32 = Color32::from_rgb(220, 38, 38);
const DANGER_SOFT: Color32 = Color32::from_rgb(254, 226, 226);
const NEUTRAL_SOFT: Color32 = Color32::from_rgb(241, 245, 249);

fn configure_style(ctx: &egui::Context) {
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.extreme_bg_color = FIELD_BG;
    visuals.faint_bg_color = FIELD_BG;
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = PRIMARY;
    visuals.selection.bg_fill = PRIMARY_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, PRIMARY);

    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(8);
    }
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(239, 246, 255);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(239, 246, 255);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, PRIMARY);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.bg_fill = PRIMARY_SOFT;
    visuals.widgets.active.weak_bg_fill = PRIMARY_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.open.bg_fill = CARD;
    visuals.widgets.open.weak_bg_fill = CARD;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.interact_size = egui::vec2(0.0, 34.0);
    style.spacing.window_margin = Margin::same(18);
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(22.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(14.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_global_style(style);
}

fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
}

fn filled_button(ui: &mut egui::Ui, label: &str, fill: Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(fill)
            .stroke(Stroke::new(0.0, Color32::TRANSPARENT))
            .corner_radius(CornerRadius::same(8))
            .min_size(egui::vec2(0.0, 36.0)),
    )
}

fn outline_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(TEXT))
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(8))
            .min_size(egui::vec2(0.0, 34.0)),
    )
}

fn input_box(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(width)
            .margin(Margin::symmetric(10, 8)),
    )
}

fn section_title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(15.0).strong().color(TEXT));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).size(12.0).color(MUTED));
    }
}

fn status_badge(ui: &mut egui::Ui, status: &str, busy: bool) {
    let (accent, soft, short) = if busy {
        (PRIMARY, PRIMARY_SOFT, "处理中")
    } else if status.contains("失败") || status.contains("错误") || status.starts_with("请") {
        (DANGER, DANGER_SOFT, "提示")
    } else if status.contains("成功") || status.contains("完成") || status.contains("已生成") {
        (SUCCESS, SUCCESS_SOFT, "完成")
    } else {
        (MUTED, NEUTRAL_SOFT, "就绪")
    };
    Frame::new()
        .fill(soft)
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.0, accent);
                ui.label(RichText::new(short).size(12.0).strong().color(accent));
            });
        });
}

fn copy_to_clipboard(ui: &egui::Ui, text: &str) {
    ui.ctx().output_mut(|out| {
        out.commands
            .push(egui::OutputCommand::CopyText(text.to_owned()))
    });
}

enum UiEvent {
    Ua(Result<String, String>),
    SaveHash(Result<String, String>),
    Jar(Result<String, String>),
    Update(Result<String, String>),
    Token(Result<String, String>),
    Ips(ScanResult),
    Push(ActionResult),
    Action(ActionResult),
    UpdateTip(Result<Option<String>, String>),
}

struct App {
    runtime: tokio::runtime::Runtime,
    tx: Sender<UiEvent>,
    rx: Receiver<UiEvent>,
    client: Client,
    store: ConfigStore,
    config: Config,
    config_copy: Config,
    url_filter: String,
    selected_name: String,
    result: String,
    reset_scroll: bool,
    status: String,
    busy: bool,
    settings_open: bool,
    push_open: bool,
    push_line_open: bool,
    ips: Vec<String>,
    tvbox_ip: String,
    push_name: String,
    push_url: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_chinese_font(cc);
        configure_style(&cc.egui_ctx);

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (tx, rx) = channel();
        let store = ConfigStore::new();
        let config = store.get();
        let app = Self {
            runtime,
            tx,
            rx,
            client: bundle::default_client(),
            store,
            config: config.clone(),
            config_copy: config.clone(),
            url_filter: String::new(),
            selected_name: String::new(),
            result: String::new(),
            reset_scroll: false,
            status: "就绪".to_owned(),
            busy: false,
            settings_open: false,
            push_open: false,
            push_line_open: false,
            ips: Vec::new(),
            tvbox_ip: String::new(),
            push_name: String::new(),
            push_url: String::new(),
        };

        let client = app.client.clone();
        let tx_tip = app.tx.clone();
        let tip_cfg = config;
        app.runtime.spawn(async move {
            let outcome = if tip_cfg.line_tip.url.is_empty() || tip_cfg.line_tip.hash.is_empty() {
                Ok(None)
            } else {
                match bundle::get_hash_to_web(&client, &tip_cfg.line_tip.url).await {
                    Ok(hash) if hash != tip_cfg.line_tip.hash => Ok(Some(tip_cfg.line_tip.name.clone())),
                    Ok(_) => Ok(None),
                    Err(e) => Err(e),
                }
            };
            let _ = tx_tip.send(UiEvent::UpdateTip(outcome));
        });

        app
    }

    fn spawn<F>(&self, future: F)
    where
        F: Future<Output = UiEvent> + Send + 'static,
    {
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let _ = tx.send(future.await);
        });
    }

    fn handle_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                UiEvent::Ua(Ok(raw)) => {
                    self.busy = false;
                    self.result = match json5::from_str::<Value>(&raw) {
                        Ok(value) => serde_json::to_string_pretty(&value).unwrap_or(raw),
                        Err(_) => raw,
                    };
                    self.reset_scroll = true;
                    self.status = "解密完成".to_owned();
                }
                UiEvent::Ua(Err(e)) => {
                    self.busy = false;
                    self.status = format!("解密失败：{e}");
                }
                UiEvent::SaveHash(Ok(hash)) => {
                    self.config.line_tip.hash = hash;
                    let _ = self.store.set(&self.config);
                    self.status = "配置已保存，线路 hash 已更新".to_owned();
                }
                UiEvent::SaveHash(Err(e)) => self.status = format!("配置已保存，但 hash 计算失败：{e}"),
                UiEvent::Jar(Ok(status)) => {
                    self.busy = false;
                    self.status = if status == "success" {
                        "下载 Jar 成功，已放到程序目录".to_owned()
                    } else {
                        "下载 Jar 失败，请检查线路".to_owned()
                    };
                }
                UiEvent::Jar(Err(e)) => {
                    self.busy = false;
                    self.status = format!("下载 Jar 失败：{e}");
                }
                UiEvent::Update(Ok(path)) => {
                    self.busy = false;
                    if path == "error" {
                        self.status = "下载失败，请检查线路".to_owned();
                    } else {
                        self.status = format!("本地包已生成：{path}");
                        self.result = path.clone();
                        self.reset_scroll = true;
                    }
                }
                UiEvent::Update(Err(e)) => {
                    self.busy = false;
                    self.status = format!("下载失败：{e}");
                }
                UiEvent::Token(Ok(token)) => {
                    self.busy = false;
                    self.config.token = token;
                    self.status = "Token 刷新成功，请点击“保存配置”生效".to_owned();
                }
                UiEvent::Token(Err(e)) => {
                    self.busy = false;
                    self.status = format!("Token 刷新失败：{e}");
                }
                UiEvent::Ips(result) => {
                    self.ips = result.ips;
                    self.tvbox_ip = self.ips.first().cloned().unwrap_or_default();
                    self.push_open = true;
                    self.status = result.message;
                }
                UiEvent::Push(result) => {
                    self.status = result.message;
                    if result.status == "success" {
                        self.push_open = false;
                    }
                }
                UiEvent::Action(result) => {
                    self.status = result.message;
                    if result.status == "success" {
                        self.push_line_open = false;
                    }
                }
                UiEvent::UpdateTip(Ok(Some(name))) => {
                    self.status = format!("线路更新提醒：{name} 已更新");
                }
                UiEvent::UpdateTip(Ok(None)) => {}
                UiEvent::UpdateTip(Err(e)) => self.status = format!("线路更新检查失败：{e}"),
            }
        }
    }

    fn save_config(&mut self) {
        let url_changed = self.config.line_tip.url != self.config_copy.line_tip.url;
        if self.config.line_tip.url.is_empty() {
            self.config.line_tip.hash.clear();
        }
        if let Err(e) = self.store.set(&self.config) {
            self.status = format!("保存失败：{e}");
            return;
        }
        self.config_copy = self.config.clone();
        self.status = "保存成功".to_owned();

        if url_changed && !self.config.line_tip.url.is_empty() && self.config.line_tip.hash.is_empty()
        {
            let client = self.client.clone();
            let url = self.config.line_tip.url.clone();
            self.spawn(async move {
                UiEvent::SaveHash(bundle::get_hash_to_web(&client, &url).await)
            });
        }
    }

    fn main_ui(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("TVBOX助手")
                            .size(24.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new("随缘录 suiyuanlu.cn · 线路解密 / 本地包 / 设备推送")
                            .size(12.5)
                            .color(MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    status_badge(ui, &self.status, self.busy);
                });
            });
            if self.status != "就绪" {
                ui.add_space(6.0);
                ui.label(RichText::new(&self.status).size(12.0).color(MUTED));
            }
        });

        ui.add_space(12.0);

        card().show(ui, |ui| {
            section_title(ui, "线路配置", "输入 TVBox 线路地址，解密或在程序目录生成本地包");
            ui.add_space(6.0);
            ui.label(RichText::new("配置地址").size(12.5).color(MUTED));
            input_box(
                ui,
                &mut self.url_filter,
                "https://... 或 clan://...",
                f32::INFINITY,
            );
            ui.add_space(6.0);
            ui.label(RichText::new("名称（选填）").size(12.5).color(MUTED));
            input_box(
                ui,
                &mut self.selected_name,
                "用于生成文件夹名，留空则使用线路文件名",
                420.0,
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if filled_button(ui, "一键解密", PRIMARY).clicked() {
                    self.crawl();
                }
                if filled_button(ui, "下载本地包", SUCCESS).clicked() {
                    self.download_local();
                }
                if outline_button(ui, "下载 Jar").clicked() {
                    self.download_jar();
                }
                if outline_button(ui, "复制内容").clicked() {
                    if !self.result.is_empty() {
                        let text = self.result.clone();
                        copy_to_clipboard(ui, &text);
                        self.status = "复制内容成功".to_owned();
                    }
                }
                if outline_button(ui, "去配置").clicked() {
                    self.settings_open = true;
                    self.config_copy = self.config.clone();
                }
                if outline_button(ui, "推送本地包").clicked() {
                    self.scan_ips();
                }
                if outline_button(ui, "推送仓库/线路").clicked() {
                    self.push_line_open = true;
                    self.push_name.clear();
                    self.push_url.clear();
                }
            });
        });

        ui.add_space(12.0);

        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "解密结果", "解密后的 JSON 或生成的本地包地址");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.result.is_empty() && ui.small_button("复制").clicked() {
                        let text = self.result.clone();
                        copy_to_clipboard(ui, &text);
                        self.status = "复制内容成功".to_owned();
                    }
                });
            });
            ui.add_space(8.0);
            let height = (ui.available_height() - 20.0).max(140.0);
            let scroll_height = (height - 20.0).max(100.0);
            Frame::new()
                .fill(FIELD_BG)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt("result-scroll")
                        .max_height(scroll_height)
                        .min_scrolled_height(scroll_height)
                        .auto_shrink([false, false]);
                    if self.reset_scroll {
                        scroll = scroll.vertical_scroll_offset(0.0);
                    }
                    scroll.show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.result)
                                .font(FontId::monospace(13.0))
                                .desired_width(f32::INFINITY)
                                .desired_rows(1)
                                .hint_text("在这里查看解密结果 / 生成后的配置地址")
                                .frame(Frame::NONE)
                                .margin(Margin::same(0)),
                        );
                    });
                });
            self.reset_scroll = false;
        });
    }

    fn crawl(&mut self) {
        if self.url_filter.trim().is_empty() {
            self.status = "请先选择线路再解密".to_owned();
            return;
        }
        let url = self.url_filter.trim().to_owned();
        self.busy = true;
        self.status = "解密中，莫着急...".to_owned();
        let client = self.client.clone();
        self.spawn(async move {
            let outcome = match bundle::ua(&client, &url).await {
                Ok(text) => Ok(tvbox_helper::extract::strip_comments(&text)),
                Err(e) => Err(e),
            };
            UiEvent::Ua(outcome)
        });
    }

    fn download_jar(&mut self) {
        if self.url_filter.trim().is_empty() {
            self.status = "请先选择线路再下载".to_owned();
            return;
        }
        let url = self.url_filter.trim().to_owned();
        self.busy = true;
        self.status = "下载中，莫着急...".to_owned();
        let client = self.client.clone();
        let desktop = bundle::output_base_dir();
        self.spawn(async move {
            UiEvent::Jar(bundle::download_jar(&client, &url, &desktop).await)
        });
    }

    fn download_local(&mut self) {
        if self.url_filter.trim().is_empty() {
            self.status = "请先选择线路再下载".to_owned();
            return;
        }
        let url = self.url_filter.trim().to_owned();
        let name = self.selected_name.trim().to_owned();
        let mut config = self.config.clone();
        config.tvbox_folder_name = "tvbox".to_owned();
        let store = self.store.clone();
        let client = self.client.clone();
        let desktop = bundle::output_base_dir();
        self.busy = true;
        self.status = "下载中，莫着急...".to_owned();
        self.spawn(async move {
            UiEvent::Update(
                bundle::update_files(&client, &store, &url, &name, &config, &desktop, 32).await,
            )
        });
    }

    fn scan_ips(&mut self) {
        self.status = "正在查找设备...".to_owned();
        self.spawn(async move { UiEvent::Ips(tvbox_helper::discover::get_ips(9978, 48).await) });
    }

    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let client = self.client.clone();
        let tx = self.tx.clone();
        let runtime = self.runtime.handle().clone();
        let mut do_save = false;
        let mut close_settings = false;

        egui::Window::new("配置")
            .open(&mut self.settings_open)
            .resizable(false)
            .collapsible(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("本地配置").size(17.0).strong().color(TEXT));
                ui.label(
                    RichText::new("所有配置数据仅保存在本地，点击「保存配置」后生效")
                        .size(12.0)
                        .color(MUTED),
                );
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                ui.label(RichText::new("自定义 Token").size(12.5).color(MUTED));
                input_box(
                    ui,
                    &mut self.config.token,
                    "支持 Token 值或链接",
                    f32::INFINITY,
                );
                if outline_button(ui, "刷新 Token").clicked() {
                    let token = self.config.token.clone();
                    if !is_refresh_token(&token) {
                        self.status = "请输入正确的 token 后再进行刷新".to_owned();
                    } else {
                        self.busy = true;
                        let client = client.clone();
                        let tx = tx.clone();
                        runtime.spawn(async move {
                            let _ = tx.send(UiEvent::Token(
                                bundle::refresh_token(&client, &token).await,
                            ));
                        });
                    }
                }

                ui.add_space(8.0);
                ui.label(RichText::new("自定义壁纸").size(12.5).color(MUTED));
                input_box(
                    ui,
                    &mut self.config.wallpaper,
                    "支持随机壁纸接口或 clan://...",
                    f32::INFINITY,
                );

                ui.add_space(8.0);
                ui.label(RichText::new("线路更新提醒").size(12.5).color(MUTED));
                input_box(
                    ui,
                    &mut self.config.line_tip.name,
                    "提醒线路名称",
                    f32::INFINITY,
                );
                input_box(
                    ui,
                    &mut self.config.line_tip.url,
                    "提醒线路地址（留空表示不提醒）",
                    f32::INFINITY,
                );

                ui.add_space(8.0);
                ui.checkbox(
                    &mut self.config.is_lines,
                    RichText::new("生成多线路（L.json）").color(TEXT),
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let clear_btn = ui.add(
                        egui::Button::new(RichText::new("清空缓存").color(DANGER))
                            .fill(CARD)
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(egui::vec2(0.0, 36.0)),
                    );
                    if clear_btn.clicked() {
                        self.config = Config::default();
                        self.config_copy = self.config.clone();
                        let _ = self.store.delete();
                        self.status = "清空成功".to_owned();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if filled_button(ui, "保存配置", PRIMARY).clicked() {
                            do_save = true;
                            close_settings = true;
                        }
                    });
                });
            });
        if close_settings {
            self.settings_open = false;
        }
        if do_save {
            self.save_config();
        }
    }

    fn push_ui(&mut self, ctx: &egui::Context) {
        if !self.push_open {
            return;
        }
        let client = self.client.clone();
        let desktop = bundle::output_base_dir();
        let tx = self.tx.clone();
        let runtime = self.runtime.handle().clone();
        egui::Window::new("推送本地包")
            .open(&mut self.push_open)
            .resizable(false)
            .collapsible(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("设备 IP").size(12.5).color(MUTED));
                if self.ips.is_empty() {
                    ui.label(
                        RichText::new("未找到可用设备，请在手机或电视打开 TVBOX")
                            .size(12.5)
                            .color(DANGER),
                    );
                } else {
                    let current = self.tvbox_ip.clone();
                    egui::ComboBox::from_id_salt("device-ip")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for ip in &self.ips {
                                if ui.selectable_label(&self.tvbox_ip == ip, ip).clicked() {
                                    self.tvbox_ip = ip.clone();
                                }
                            }
                        });
                }
                input_box(ui, &mut self.tvbox_ip, "http://ip:9978", f32::INFINITY);
                ui.add_space(8.0);
                if filled_button(ui, "上传", PRIMARY).clicked() {
                    if self.tvbox_ip.trim().is_empty() {
                        self.status = "请在手机或电视打开TVBOX".to_owned();
                    } else {
                        let ip = normalize_base(&self.tvbox_ip);
                        let client = client.clone();
                        let desktop = desktop.clone();
                        let tx = tx.clone();
                        runtime.spawn(async move {
                            let result =
                                tvbox_helper::upload::push_to_android(&ip, &client, &desktop).await;
                            let _ = tx.send(UiEvent::Push(result));
                        });
                    }
                }
            });
    }
}

fn normalize_base(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    }
}

fn is_refresh_token(token: &str) -> bool {
    token.len() == 32 && token.chars().all(|c| c.is_ascii_alphanumeric())
}

fn install_chinese_font(cc: &eframe::CreationContext<'_>) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert(
                "chinese".to_owned(),
                Arc::new(FontData::from_owned(bytes)),
            );
            if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
                family.insert(0, "chinese".to_owned());
            }
            if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
                family.push("chinese".to_owned());
            }
            cc.egui_ctx.set_fonts(fonts);
            return;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.handle_events();
        if self.busy {
            ui.ctx().request_repaint();
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(20)))
            .show(ui, |ui| {
                self.main_ui(ui);
            });
        let ctx = ui.ctx().clone();
        self.settings_ui(&ctx);
        self.push_ui(&ctx);
        self.push_line_ui(&ctx);
    }
}

impl App {
    fn push_line_ui(&mut self, ctx: &egui::Context) {
        if !self.push_line_open {
            return;
        }
        let client = self.client.clone();
        let tx = self.tx.clone();
        let runtime = self.runtime.handle().clone();
        egui::Window::new("推送仓库/线路")
            .open(&mut self.push_line_open)
            .resizable(false)
            .collapsible(false)
            .default_width(400.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("仓库/线路名称（选填）").size(12.5).color(MUTED));
                input_box(ui, &mut self.push_name, "留空将使用默认名称", f32::INFINITY);
                ui.add_space(4.0);
                ui.label(RichText::new("仓库/线路地址").size(12.5).color(MUTED));
                input_box(ui, &mut self.push_url, "clan:// 或 http:// 开头", f32::INFINITY);
                ui.add_space(4.0);
                ui.label(
                    RichText::new("需要打开 TVBOX 配置地址的页面再推送")
                        .size(12.0)
                        .color(MUTED),
                );
                ui.add_space(8.0);
                if filled_button(ui, "推送", PRIMARY).clicked() {
                    if !self.push_url.starts_with("clan") && !self.push_url.starts_with("http") {
                        self.status = "请输入正确的仓库/线路地址再推送".to_owned();
                    } else if self.tvbox_ip.trim().is_empty() {
                        self.status = "请在手机或电视打开TVBOX".to_owned();
                    } else {
                        let ip = normalize_base(&self.tvbox_ip);
                        let store = serde_json::json!({
                            "do": "pushStore",
                            "name": self.push_name,
                            "url": self.push_url,
                        });
                        let api = serde_json::json!({"url": self.push_url, "do": "api"});
                        let client = client.clone();
                        let tx = tx.clone();
                        runtime.spawn(async move {
                            let first =
                                tvbox_helper::upload::action_to_android(&ip, &client, &store).await;
                            let second =
                                tvbox_helper::upload::action_to_android(&ip, &client, &api).await;
                            let _ = tx.send(UiEvent::Action(if first.status == "error" {
                                first
                            } else {
                                second
                            }));
                        });
                    }
                }
            });
    }
}

fn main() {
    let icon = Arc::new(egui::IconData {
        rgba: include_bytes!("../../assets/icon.rgba").to_vec(),
        width: 128,
        height: 128,
    });
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([940.0, 720.0])
            .with_min_inner_size([840.0, 640.0])
            .with_title("TVBOX助手(随缘录suiyuanlu.cn)")
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "TVBOX助手(随缘录suiyuanlu.cn)",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
    .expect("启动 GUI 失败");
}
