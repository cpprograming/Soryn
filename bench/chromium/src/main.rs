use std::{
    env, fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{WebContext, WebView, WebViewBuilder};

const PAGE: &str = include_str!("page.html");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [profile, scenario, seconds] = args.as_slice() else {
        return Err(
            "Usage: soryn-chromium-probe PROFILE single|loaded|sleeping|minimized|switch SECONDS"
                .into(),
        );
    };
    let (loaded, minimized, switch) = match scenario.as_str() {
        "single" | "sleeping" => (1, false, false),
        "loaded" => (21, false, false),
        "minimized" => (1, true, false),
        "switch" => (1, false, true),
        _ => return Err("Unknown scenario".into()),
    };
    let duration = Duration::from_secs(seconds.parse()?);
    let tabs: Vec<_> = (0..if scenario == "single" { 1 } else { 21 })
        .map(|index| PAGE.replace("__TAB__", &(index + 1).to_string()))
        .collect();
    let profile = PathBuf::from(profile);
    fs::create_dir_all(&profile)?;
    let mut context = WebContext::new(Some(profile));
    let event_loop = EventLoopBuilder::<usize>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title(format!("Soryn Chromium – {scenario}"))
        .with_inner_size(LogicalSize::new(1000, 700))
        .build(&event_loop)?;
    let proxy = event_loop.create_proxy();
    let mut views = Vec::new();
    for index in 0..loaded {
        views.push(open(
            &mut context,
            &window,
            &proxy,
            &tabs,
            index,
            index == 0,
        )?);
    }
    let mut awaiting = loaded;
    let mut deadline = None;
    let mut switch_started = None;
    let mut switching = switch;
    event_loop.run(move |event, _, flow| {
        *flow = deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        match event {
            Event::UserEvent(index) => {
                if let Some(started) = switch_started.take() {
                    let started: Instant = started;
                    println!(
                        "switched tab={} ms={}",
                        index + 1,
                        started.elapsed().as_millis()
                    );
                    views.clear();
                    *flow = ControlFlow::Exit;
                    return;
                }
                awaiting -= 1;
                if awaiting == 0 {
                    window.set_minimized(minimized);
                    println!("ready tabs={} loaded={loaded}", tabs.len());
                    let end = Instant::now() + duration;
                    deadline = Some(end);
                    *flow = ControlFlow::WaitUntil(end);
                }
            }
            Event::NewEvents(_) if deadline.is_some_and(|end| Instant::now() >= end) => {
                views.clear();
                if switching {
                    switching = false;
                    switch_started = Some(Instant::now());
                    match open(&mut context, &window, &proxy, &tabs, 1, true) {
                        Ok(view) => {
                            views.push(view);
                            deadline = Some(Instant::now() + Duration::from_secs(10));
                            *flow = ControlFlow::WaitUntil(deadline.unwrap());
                        }
                        Err(error) => {
                            eprintln!("{error}");
                            *flow = ControlFlow::Exit;
                        }
                    }
                } else {
                    *flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                views.clear();
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

fn open(
    context: &mut WebContext,
    window: &tao::window::Window,
    proxy: &tao::event_loop::EventLoopProxy<usize>,
    tabs: &[String],
    index: usize,
    visible: bool,
) -> wry::Result<WebView> {
    let proxy = proxy.clone();
    WebViewBuilder::new_with_web_context(context)
        .with_html(&tabs[index])
        .with_visible(visible)
        .with_ipc_handler(move |request| {
            if request.body() == "ready" {
                let _ = proxy.send_event(index);
            }
        })
        .build(window)
}
