mod history;
mod model;
mod storage;
mod sys;
mod text;
mod ui;

fn main() -> eframe::Result {
    match std::env::args().nth(1).as_deref() {
        None => ui::run(),
        Some("--print") => {
            print_once();
            Ok(())
        }
        Some(_) => {
            eprintln!("Usage: iprocess [--print]\n  --print  list apps by real memory and exit");
            std::process::exit(2);
        }
    }
}

/// Text version of the main list, handy over SSH and to check the numbers.
fn print_once() {
    let mut sampler = sys::Sampler::new();
    sampler.sample();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let mut model = model::Model::default();
    model.update(sampler.sample(), &sys::apps::running_apps());

    let sample = &model.sample;
    let m = &sample.memory;
    let gb = |value: u64| value as f64 / f64::from(1 << 30);
    println!(
        "Used {:.2} GB = processes {:.2} + shared {:.2} + kernel {:.2} + compressed {:.2}",
        gb(m.used()),
        gb(m.apps),
        gb(m.shared),
        gb(m.system),
        gb(m.compressed)
    );
    println!(
        "Cache {:.2} GB, free {:.2} GB, swap {:.2} GB",
        gb(m.cache),
        gb(m.free),
        gb(m.swap_used)
    );
    println!(
        "CPU {:.1}%, GPU {:.1}%, disk {:.0} KB/s, network {:.0} KB/s\n",
        sample.cpu() * 100.0,
        sample.gpu.unwrap_or(0.0) * 100.0,
        (sample.disk.0 + sample.disk.1) / 1024.0,
        (sample.network.0 + sample.network.1) / 1024.0
    );
    println!(
        "{:>7} {:>9} {:>10} {:>6} {:>6}  NAME",
        "PID", "MEMORY", "COMPRESSED", "CPU%", "GPU%"
    );
    let mut groups: Vec<_> = model.groups.iter().map(|g| (&g.total, g)).collect();
    groups.sort_by(|a, b| model::compare(model::Column::Memory, false, a.0, b.0));
    for (total, group) in groups {
        println!(
            "{:>7} {:>6} MB {:>7} MB {:>6.1} {:>6.1}  {} ({})",
            group.key.pid,
            total.memory >> 20,
            total.packed >> 20,
            total.cpu * 100.0,
            total.gpu * 100.0,
            group.name,
            group.members.len()
        );
    }
}
