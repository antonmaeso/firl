//! `firl`: a firl phone in the terminal, for trying the network between
//! two computers (fast track A.4). Dev only: the keys live in a file.
//!
//! ```text
//! firl --dir ~/.firl-alice --relay https://pi.local:3340
//! ```
//! Then type `help`.

use firl_node::driver::Driver;
use firl_node::host::{dht_directory, open_dev_phone};
use firl_node::meet::short;
use firl_node::{Contact, Node};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

type Phone = Arc<Driver<firl_node::IrohNetHandle>>;

#[cfg(feature = "test-codes")]
const TEST_HELP: &str = "
  testcode                    TEST ONLY: a code valid for an hour, for other test builds";
#[cfg(not(feature = "test-codes"))]
const TEST_HELP: &str = "";

const HELP: &str = "\
commands:
  id                          this phone's key, endpoint and relay
  code                        show a meeting code (valid 2 minutes)
  meet <code>                 paste the other phone's code
  contacts                    people you've met
  direct <endpoint> <ip:port> reach an endpoint directly (same network, no relay)
  create <name> <contact#>... start a group (everyone must have met everyone)
  groups                      your groups
  add <group#> <contact#>     add someone to a group
  say <group#> <text>         send a message
  read <group#>               show a group's messages
  sync                        catch up on every group now
  recovery <file>             set up recovery: writes your 24 words to a NEW file (keep it safe, off this computer)
  restore <file>              on a NEW phone (empty --dir): recover from the words in <file>
  find                        look in the directory now for contacts who moved to a new phone
  friends <contact#>...       choose at least 3 recovery friends (Three Amigos, ADR 0063)
  vouch <new#> <lost#>        contact <new#> is the new phone of <lost#>, who lost theirs: vouch (`last`: the newest contact)
  lost                        on a new phone: the recovery under way, and the lost phone's friends
  vouchers <friend#>...       on a new phone: which of those friends will vouch (numbers from `lost`)
  ask                         on a new phone: ask the vouchers met so far to sign
  touch                       meet by touch (ADR 0045), by hand: what this phone gives in one
  touched <hex>               what the other phone gave: both then show the same emoji
  emoji                       the meeting to compare
  confirm                     it's them: met once both confirmed
  pieces <modulus>            DEV: hold recovery pieces (ADR 0069) with an RSA-2048 key kept elsewhere,
                              and list the requests waiting for it: `asks <id> <message>`
  piece <id> <answer>         DEV: that key's answer, message^d mod modulus
  help <contact#>             help <contact#> recover, for ten minutes; then meet their new phone
  later <hours>               DEV: move this phone's clock on (every phone in a test together)
  needed <1|2|3>              DEV: how many friends must vouch (every phone in a test the same)
  quit";

struct Args {
    dir: PathBuf,
    relay: Option<String>,
    bind: Option<SocketAddr>,
    relay_only: bool,
    /// DHT bootstrap nodes instead of Mainline's usual ones.
    dht: Option<Vec<String>>,
    /// No directory at all (no recovery discovery).
    no_directory: bool,
}

fn args() -> Result<Args, String> {
    let mut dir = None;
    let mut relay = None;
    let mut bind = None;
    let mut relay_only = false;
    let mut dht = None;
    let mut no_directory = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dir" => dir = it.next().map(PathBuf::from),
            "--relay" => relay = it.next(),
            "--relay-only" => relay_only = true,
            "--dht" => {
                let list = it.next().ok_or("--dht needs host:port[,host:port...]")?;
                dht = Some(list.split(',').map(String::from).collect());
            }
            "--no-directory" => no_directory = true,
            "--bind" => {
                bind = Some(
                    it.next()
                        .ok_or("--bind needs ip:port")?
                        .parse()
                        .map_err(|e| format!("--bind: {e}"))?,
                )
            }
            "-h" | "--help" => {
                return Err(
                    "usage: firl --dir <folder> [--relay <url>] [--relay-only] [--bind <ip:port>] \
                     [--dht <host:port,...> | --no-directory]"
                        .into(),
                )
            }
            other => return Err(format!("unknown argument {other} (try --help)")),
        }
    }
    Ok(Args {
        dir: dir.ok_or("--dir <folder> is required")?,
        relay,
        bind,
        relay_only,
        dht,
        no_directory,
    })
}

fn contacts(phone: &Phone) -> Vec<Contact> {
    let mut c = phone.contacts();
    c.sort_by_key(|c| c.cert.body.met_at);
    c
}

fn groups(phone: &Phone) -> Vec<(firl_node::GroupId, String)> {
    let node = phone.node();
    let mut g: Vec<_> = node
        .groups()
        .map(|(id, g)| (*id, g.name().unwrap_or("?").to_string()))
        .collect();
    g.sort_by(|a, b| a.1.cmp(&b.1).then(a.0 .0.cmp(&b.0 .0)));
    g
}

fn who(node: &Node, k: &firl_node::PublicKey) -> String {
    if *k == node.id() {
        "me".into()
    } else {
        node.contact(*k)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| short(k))
    }
}

fn pick<T: Clone>(list: &[T], n: Option<&str>) -> Result<T, String> {
    let i: usize = n
        .ok_or("which number?")?
        .parse()
        .map_err(|_| "not a number")?;
    list.get(i.wrapping_sub(1))
        .cloned()
        .ok_or_else(|| format!("no #{i}"))
}

/// Prints messages that arrived since last time.
fn show_new(phone: &Phone, seen: &mut BTreeMap<firl_node::GroupId, usize>) {
    for (g, name) in groups(phone) {
        let mut node = phone.node();
        let Ok(lines) = node.messages(g) else {
            continue;
        };
        let from = seen.get(&g).copied().unwrap_or(0);
        for l in lines.iter().skip(from) {
            if l.author != node.id() {
                let text = l.text.as_deref().unwrap_or("<can't read yet>");
                println!("[{name}] {}: {text}", who(&node, &l.author));
            }
        }
        seen.insert(g, lines.len());
    }
}

async fn run(phone: &Phone, line: &str) -> Result<bool, String> {
    let mut words = line.split_whitespace();
    let Some(cmd) = words.next() else {
        return Ok(true);
    };
    let now = || (firl_node::driver::system_clock())();
    match cmd {
        // With a number it's a friend's recovery, further down.
        "help" if line.split_whitespace().count() == 1 => println!("{HELP}{TEST_HELP}"),
        "quit" | "exit" => return Ok(false),
        "id" => {
            let node = phone.node();
            let e = node.endpoint().ok_or("no endpoint")?;
            println!("key {}", short(&node.id()));
            println!(
                "endpoint {}",
                e.endpoint
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            );
            println!("relay {}", e.relay.as_deref().unwrap_or("(none)"));
            println!("listening on {:?}", phone.net().local_addrs());
        }
        "code" => {
            let code = phone.node().meet_code(now()).map_err(|e| e.to_string())?;
            println!("Your code (send it to the other phone; valid 2 minutes):\n{code}");
        }
        #[cfg(feature = "test-codes")]
        "testcode" => {
            let code = phone
                .node()
                .test_meet_code(now())
                .map_err(|e| e.to_string())?;
            println!("Your TEST code (valid 1 hour, while this stays open; works once):\n{code}");
        }
        "meet" => {
            let code = words.next().ok_or("paste their code after meet")?;
            match phone.meet(code).await.map_err(|e| e.to_string())? {
                Some(c) => println!("Met {}.", c.name),
                None => println!("Waiting: when they paste your code, you're met."),
            }
        }
        "contacts" => {
            for (i, c) in contacts(phone).iter().enumerate() {
                println!("{}. {}", i + 1, c.name);
            }
        }
        "direct" => {
            let hex = words.next().ok_or("direct <endpoint> <ip:port>")?;
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .filter_map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
                .collect();
            let endpoint: [u8; 32] = bytes.try_into().map_err(|_| "endpoint is 64 hex digits")?;
            let addr: SocketAddr = words
                .next()
                .ok_or("ip:port?")?
                .parse()
                .map_err(|e| format!("{e}"))?;
            phone.net().add_direct(endpoint, addr);
            println!("ok");
        }
        "create" => {
            let name = words.next().ok_or("create <name> <contact#>...")?;
            let all = contacts(phone);
            let mut members = Vec::new();
            for w in words {
                members.push(pick(&all, Some(w))?.id());
            }
            phone
                .create_group(name, &members)
                .await
                .map_err(|e| e.to_string())?;
            println!("Created {name}.");
        }
        "groups" => {
            for (i, (g, name)) in groups(phone).iter().enumerate() {
                let n = phone
                    .node()
                    .group(*g)
                    .map(|g| g.active_members().len())
                    .unwrap_or(0);
                println!("{}. {name} ({n} members)", i + 1);
            }
        }
        "add" => {
            let (g, _) = pick(&groups(phone), words.next())?;
            let c = pick(&contacts(phone), words.next())?;
            phone
                .add_member(g, c.id())
                .await
                .map_err(|e| e.to_string())?;
            println!("Added {}.", c.name);
        }
        "say" => {
            let (g, _) = pick(&groups(phone), words.next())?;
            let text: Vec<&str> = words.collect();
            if text.is_empty() {
                return Err("say <group#> <text>".into());
            }
            phone
                .send(g, &text.join(" "))
                .await
                .map_err(|e| e.to_string())?;
        }
        "read" => {
            let (g, name) = pick(&groups(phone), words.next())?;
            let mut node = phone.node();
            let lines = node.messages(g).map_err(|e| e.to_string())?;
            println!("-- {name} --");
            for l in lines {
                let text = l.text.as_deref().unwrap_or("<can't read yet>");
                println!("{}: {text}", who(&node, &l.author));
            }
        }
        "sync" => {
            for (_, r) in phone.sync_all().await {
                println!(
                    "{} answered, {} new, {} unreachable",
                    r.responders.len(),
                    r.received,
                    r.failed.len()
                );
            }
        }
        "recovery" => {
            let path = words
                .next()
                .ok_or("recovery <file>: where to write your words")?;
            // Created new and private; never printed, never kept here.
            let mut file = new_private_file(path)?;
            let words = phone
                .node()
                .set_up_recovery(now())
                .map_err(|e| e.to_string())?;
            use std::io::Write;
            writeln!(file, "{}", *words).map_err(|e| e.to_string())?;
            println!(
                "Your 24 recovery words are in {path}. Write them down or print them, keep \
                 them somewhere safe, and delete the file. Anyone with them can take over \
                 your identity. Contacts you meet from now on can find your next phone."
            );
        }
        "restore" => {
            let path = words
                .next()
                .ok_or("restore <file>: the file with your 24 words")?;
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            phone.recover(&text).await.map_err(|e| e.to_string())?;
            println!(
                "Recovering: your contacts' phones will find this one through the directory \
                 (keep this open; `contacts` shows who is back)."
            );
        }
        "find" => {
            phone.directory_round(true).await;
            println!("Looked. `contacts` shows who is reachable now.");
        }
        "friends" => {
            let list = contacts(phone);
            let chosen = words
                .map(|n| pick(&list, Some(n)).map(|c| c.id()))
                .collect::<Result<Vec<_>, _>>()?;
            phone
                .choose_recovery_friends(&chosen, None)
                .await
                .map_err(|e| e.to_string())?;
            println!("Recovery friends chosen: {}.", chosen.len());
        }
        "vouch" => {
            let list = contacts(phone);
            // `last`: the contact met most recently (the new phone, just met).
            let last = list.len().to_string();
            let number = |w: Option<&str>| match w {
                Some("last") => Some(last.clone()),
                other => other.map(String::from),
            };
            let new = pick(&list, number(words.next()).as_deref())?.id();
            let lost = pick(&list, number(words.next()).as_deref())?.id();
            phone
                .vouch_for(new, lost)
                .await
                .map_err(|e| e.to_string())?;
            println!("Vouching: their new phone can now ask you to sign.");
        }
        "lost" => {
            let node = phone.node();
            match node.lost_key() {
                None => println!("No recovery under way."),
                Some(l) => {
                    println!(
                        "Recovering {}: {} of these friends must vouch{}",
                        short(&l.key),
                        l.needed,
                        if l.done { " (done: all vouched)" } else { "" }
                    );
                    for (i, f) in l.friends.iter().enumerate() {
                        let mark = match (l.signed.contains(f), l.vouchers.contains(f)) {
                            (true, _) => "vouched",
                            (_, true) => "chosen",
                            _ => "",
                        };
                        println!("{}. {} {mark}", i + 1, who(&node, f));
                    }
                }
            }
        }
        "vouchers" => {
            let friends = phone
                .node()
                .lost_key()
                .ok_or("no recovery under way: meet one of their friends first")?
                .friends;
            let chosen = words
                .map(|n| pick(&friends, Some(n)))
                .collect::<Result<Vec<_>, _>>()?;
            phone
                .choose_vouchers(&chosen)
                .await
                .map_err(|e| e.to_string())?;
            println!("Vouchers chosen; those met were asked.");
        }
        "ask" => {
            phone.ask_vouches().await;
            let done = phone.node().lost_key().is_some_and(|l| l.done);
            println!(
                "{}",
                if done {
                    "All vouched."
                } else {
                    "Asked those met so far."
                }
            );
        }
        "touch" => {
            let offer = phone.node().touch_offer(now()).map_err(|e| e.to_string())?;
            println!("Touch {}", to_hex(&offer));
        }
        "touched" => {
            let theirs = from_hex(words.next().ok_or("touched <hex>")?)?;
            phone.touched(&theirs).await.map_err(|e| e.to_string())?;
            println!("Touched: see emoji.");
        }
        "emoji" => match phone.node().meeting(now()) {
            Some(m) => {
                let names: Vec<_> = firl_node::meeting::emoji::show(&m.emoji)
                    .iter()
                    .map(|(_, name)| *name)
                    .collect();
                println!("{}? {}", m.name, names.join(", "));
            }
            None => println!("No meeting yet."),
        },
        "confirm" => match phone.confirm_meeting().await.map_err(|e| e.to_string())? {
            Some(c) => println!("Met {}.", c.name),
            None => println!("Waiting: when they confirm too, you're met."),
        },
        // The friend's part of recovery with words (ADR 0069). The key stays
        // with whoever types these: this phone never has it. The core takes a
        // key that no chip vouches for only from dev builds.
        "pieces" => {
            let n = from_hex(words.next().ok_or("pieces <modulus>")?)?;
            let mut node = phone.node();
            for (id, _, _) in node.words_key_makes() {
                node.words_key_made(&id, n.clone(), b"terminal phone".to_vec())
                    .map_err(|e| e.to_string())?;
                println!("Key given.");
            }
            let mut waiting = 0;
            for (id, _, _) in node.words_friend_requests() {
                if let Some((message, _, _)) = node.words_rsa_request(&id) {
                    println!("asks {id} {}", to_hex(&message));
                    waiting += 1;
                }
            }
            println!("{waiting} waiting.");
        }
        "piece" => {
            let id = words.next().ok_or("piece <id> <answer>")?;
            let answer = from_hex(words.next().ok_or("piece <id> <answer>")?)?;
            let answer = answer.try_into().map_err(|_| "an answer has 256 bytes")?;
            phone
                .node()
                .words_rsa_done(id, answer)
                .map_err(|e| e.to_string())?;
            println!("Answered.");
        }
        "help" => {
            let owner = pick(&contacts(phone), words.next())?;
            phone.node().words_open_help(owner.id(), now() + 600);
            println!("Helping {}: meet their new phone.", owner.name);
        }
        "later" => {
            let hours: u64 = words
                .next()
                .ok_or("later <hours>")?
                .parse()
                .map_err(|_| "not a number")?;
            firl_node::driver::dev_clock::move_on(hours * 3600);
            println!("Clock moved on {hours} h.");
        }
        "needed" => {
            let n: usize = words
                .next()
                .ok_or("needed <1|2|3>")?
                .parse()
                .map_err(|_| "not a number")?;
            firl_node::dev_vouches::set(n);
            let now = firl_node::dev_vouches::needed().unwrap_or(3);
            println!("{now} friends must vouch.");
        }
        other => return Err(format!("unknown command {other} (try help)")),
    }
    Ok(true)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Result<Vec<u8>, String> {
    let digits = text
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<Vec<_>>>()
        .filter(|d| d.len() % 2 == 0)
        .ok_or("not hex")?;
    Ok(digits.chunks(2).map(|d| d[0] << 4 | d[1]).collect())
}

/// A new file only this user can read.
fn new_private_file(path: &str) -> Result<std::fs::File, String> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path).map_err(|e| format!("{path}: {e}"))
}

#[tokio::main]
async fn main() {
    let args = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let opened = open_dev_phone(&args.dir, args.relay.as_deref(), args.bind, args.relay_only).await;
    let phone = match opened {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if !args.no_directory {
        match dht_directory(args.dht.as_deref()) {
            Ok(d) => phone.set_directory(d),
            Err(e) => println!("! no directory (recovery discovery off): {e}"),
        }
    }
    println!("firl (dev) — key {}. Type help.", short(&phone.node().id()));
    #[cfg(feature = "test-codes")]
    println!("TEST BUILD: accepts meeting codes that last an hour. Never ship it.");
    // Background: catch up on start, then every two seconds deliver what
    // waits, sync what contacts poked about, and print what arrived.
    let bg = phone.clone();
    tokio::spawn(async move {
        let mut seen = BTreeMap::new();
        bg.sync_all().await;
        show_new(&bg, &mut seen);
        loop {
            bg.step().await;
            show_new(&bg, &mut seen);
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    // Apart from the loop above: waiting for a phone that's away mustn't
    // delay messages from the others.
    let retries = phone.clone();
    tokio::spawn(async move {
        loop {
            retries.retry().await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    // The directory, once a minute: republish after a recovery, find
    // contacts who moved (ADR 0047).
    let finder = phone.clone();
    tokio::spawn(async move {
        loop {
            finder.directory_round(false).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        match run(&phone, &line).await {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => println!("! {e}"),
        }
    }
    phone.net().close().await;
}
