//! Listens on the microphone and prints what it hears: `listen [MIC-ID]`
//! (no id: the scanner's own, else the default). Lists the microphones.
fn main() {
    for m in pagelifter_voice::microphones() {
        println!("mic {:?}  {}", m.id, m.name);
    }
    let id = std::env::args().nth(1);
    let l = pagelifter_voice::Listener::start(
        pagelifter_voice::Source::Microphone(id),
        pagelifter_voice::default_dir(),
    );
    let mut level = 0.0f32;
    for e in l.events() {
        match e {
            pagelifter_voice::VoiceEvent::Level(v) => {
                if (v - level).abs() > 0.15 {
                    println!("level {v:.2}");
                    level = v;
                }
            }
            e => println!("{e:?}"),
        }
    }
}
