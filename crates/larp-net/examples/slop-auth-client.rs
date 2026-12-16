//! Interactive headless QUIC probe. No game rendering, ped, NUI or native simulation.
use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use larp_net::{Client, Event, Identity};
use serde_json::{Value,json};

fn main() -> Result<(),Box<dyn std::error::Error>> {
    let args:Vec<String>=std::env::args().collect();
    let client=Client::connect_bot(&args[1],&args[3],Identity::load_or_create(std::path::Path::new(&args[2]))?)?;
    let (tx,rx)=mpsc::channel();
    std::thread::spawn(move||{for line in std::io::stdin().lock().lines(){match line{Ok(line)=>{if tx.send(line).is_err(){return}},Err(_)=>return}}});
    let started=Instant::now();
    loop {
        for line in rx.try_iter() {
            let data:Value=serde_json::from_str(&line)?;
            match data["kind"].as_str() {
                Some("event")=>client.emit(data["name"].as_str().ok_or("event name")?,data["args"].as_array().ok_or("event args")?.clone()),
                Some("command")=>client.command(data["line"].as_str().ok_or("command line")?),
                Some("stop")=>return Ok(()),
                _=>return Err("unknown probe instruction".into()),
            }
        }
        for event in client.events() {
            let value=match event {
                Event::Connected{id,players}=>json!({"kind":"connected","id":id,"players":players}),
                Event::Script{name,args}=>json!({"kind":"event","name":name,"args":args}),
                Event::Joined(player)=>json!({"kind":"joined","id":player.id,"name":player.name}),
                Event::Left(id)=>json!({"kind":"left","id":id}),
                Event::Notice(text)=>json!({"kind":"notice","text":text}),
                Event::Refused(text)|Event::Disconnected(text)=>json!({"kind":"disconnected","text":text}),
                _=>continue,
            };
            println!("{value}");std::io::stdout().flush()?;
        }
        if started.elapsed().as_secs()>180{return Err("probe deadline".into())}
        std::thread::sleep(Duration::from_millis(10));
    }
}
