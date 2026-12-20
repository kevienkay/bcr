mod bench;
mod engine;
mod probe;
mod surface;

use gpui_kit::{
    component::theme::{Theme, ThemeMode},
    *,
};
use std::path::PathBuf;

gpui_kit::actions!(probe, [Quit]);

#[derive(Clone)]
struct Config {
    lines: usize,
    benchmark: bool,
    exit_after: bool,
    output: PathBuf,
    files: Option<(PathBuf, PathBuf)>,
    highlight: bool,
}

impl Config {
    fn parse() -> anyhow::Result<Self> {
        let mut c = Self {
            lines: 10_000,
            benchmark: false,
            exit_after: false,
            output: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("results/benchmark.json"),
            files: None,
            highlight: false,
        };
        let mut args = std::env::args().skip(1);
        let mut paths = Vec::new();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--lines" => {
                    c.lines = args
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--lines 缺少数值"))?
                        .parse()?
                }
                "--benchmark" => c.benchmark = true,
                "--exit-after-benchmark" => c.exit_after = true,
                "--highlight" => c.highlight = true,
                "--output" => {
                    c.output = args
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--output 缺少路径"))?
                        .into()
                }
                "--help" => {
                    println!(
                        "bcr-gpui-probe [LEFT RIGHT] [--lines 100000] [--highlight] [--benchmark] [--exit-after-benchmark] [--output result.json]\n仅在内存中编辑，不覆盖输入文件。BCR_BIN 指定 bcr 引擎。"
                    );
                    std::process::exit(0);
                }
                _ if arg.starts_with('-') => anyhow::bail!("未知参数：{arg}"),
                _ => paths.push(PathBuf::from(arg)),
            }
        }
        anyhow::ensure!(
            (1..=1_000_000).contains(&c.lines),
            "--lines 范围 1..1000000"
        );
        if !paths.is_empty() {
            anyhow::ensure!(paths.len() == 2, "需要左右两个文件路径");
            c.files = Some((paths.remove(0), paths.remove(0)));
        }
        Ok(c)
    }
}

fn main() -> anyhow::Result<()> {
    let config = Config::parse()?;
    anyhow::ensure!(
        engine::default_binary().is_file(),
        "先在仓库根目录 cargo build --release，或设置 BCR_BIN"
    );
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
            use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
            cx.set_menus([
                Menu::new("bcr GPUI").items([MenuItem::action("退出验证程序", Quit)]),
                Menu::new("编辑").items([
                    MenuItem::action("撤销", Undo),
                    MenuItem::action("重做", Redo),
                    MenuItem::separator(),
                    MenuItem::action("剪切", Cut),
                    MenuItem::action("复制", Copy),
                    MenuItem::action("粘贴", Paste),
                    MenuItem::action("全选", SelectAll),
                ]),
            ]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.), px(900.)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("bcr · GPUI 验证".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                Theme::change(ThemeMode::Light, Some(window), cx);
                cx.activate(true);
                cx.new(|cx| probe::Probe::new(config, window, cx))
            })
            .detach_and_log_err(cx);
        });
    Ok(())
}

#[cfg(test)]
mod tests;
