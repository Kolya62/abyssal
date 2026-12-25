// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Transfers over good and bad lines, in memory and from file to file.

use super::*;
use abyssal_core::random::{GameRng, MtRandom};

#[test]
fn requests_and_messages_come_through() {
    let requests = [
        FileRequest::Want {
            kind: FileKind::Submarine,
            what: Some(("Boat".to_owned(), "AB12".to_owned())),
        },
        FileRequest::Want {
            kind: FileKind::CampaignSave,
            what: None,
        },
        FileRequest::Progress {
            id: 3,
            expects: 5000,
            seen: 9000,
        },
        FileRequest::Cancel { id: 9 },
    ];
    for request in requests {
        let mut w = BitWriter::new();
        request.write(&mut w);
        let bytes = w.finish();
        assert_eq!(FileRequest::read(&mut BitReader::new(&bytes)), Ok(request));
    }
    let messages = [
        FileMessage::Announce {
            id: 1,
            kind: FileKind::Mod,
            size: 77,
            name: "a.sub".to_owned(),
        },
        FileMessage::Data {
            id: 1,
            offset: 1000,
            bytes: vec![1, 2, 3],
        },
        FileMessage::SameMachine {
            id: 1,
            kind: FileKind::Submarine,
            path: "/a/b.sub".to_owned(),
        },
        FileMessage::Cancel { id: 1 },
    ];
    for message in messages {
        let mut w = BitWriter::new();
        message.write(&mut w);
        let bytes = w.finish();
        assert_eq!(FileMessage::read(&mut BitReader::new(&bytes)), Ok(message));
    }
}

/// Sends a file over a line that loses and mixes up packets; returns it and the seconds it took.
fn transfer(data: &[u8], loss: f64) -> (Option<Vec<u8>>, f64) {
    let mut rng = MtRandom::from_u32(5);
    let (mut sender, mut receiver) = (FileSender::default(), FileReceiver::default());
    assert!(sender.start(1, FileKind::Submarine, "x.sub", Arc::from(data)));
    assert!(!sender.start(1, FileKind::Submarine, "x.sub", Arc::from(data)));
    let mut now = 1.0;
    let mut line: Vec<FileMessage> = Vec::new();
    while now < 600.0 {
        now += STEP;
        sender.update(now, &mut |client, m| {
            assert_eq!(client, 1);
            line.push(m.clone());
        });
        if line.len() > 1 && rng.next_double() < loss {
            line.swap(0, 1);
        }
        let mut answers = Vec::new();
        for m in std::mem::take(&mut line) {
            if rng.next_double() < loss {
                continue;
            }
            if let Some(news) = receiver.take(m, now, &mut answers) {
                let FileNews::Received { data, name, .. } = news else {
                    panic!("{news:?}");
                };
                assert_eq!(name, "x.sub");
                for (answer, reliable) in answers {
                    assert!(reliable || matches!(answer, FileRequest::Progress { .. }));
                    if let FileRequest::Progress { id, expects, seen } = answer {
                        sender.progress(1, id, expects, seen, now);
                    }
                }
                assert!(!sender.busy_with(1));
                return (Some(data), now);
            }
        }
        for (answer, reliable) in answers {
            if !reliable && rng.next_double() < loss {
                continue;
            }
            if let FileRequest::Progress { id, expects, seen } = answer {
                sender.progress(1, id, expects, seen, now);
            }
        }
    }
    (None, now)
}

#[test]
fn a_file_arrives_whole_even_over_a_bad_line() {
    let data: Vec<u8> = (0..300_500u32).map(|i| (i * 7 % 251) as u8).collect();
    let (got, seconds) = transfer(&data, 0.0);
    assert!(got.as_deref() == Some(&data[..]));
    assert!(seconds < 10.0, "{seconds}");
    let (got, _) = transfer(&data, 0.1);
    assert!(got.as_deref() == Some(&data[..]));
    let (got, _) = transfer(&[], 0.0);
    assert!(got.is_none(), "an empty file is no file");
}

#[test]
fn a_kind_of_files_can_be_stopped() {
    let mut sender = FileSender::default();
    let data: Arc<[u8]> = vec![1; 5000].into();
    let save = FileKind::CampaignSave;
    assert!(sender.start(1, save, "a.save", Arc::clone(&data)));
    assert!(sender.start(2, FileKind::Submarine, "b.sub", Arc::clone(&data)));
    sender.stop(save);
    assert!(!sender.busy_with(1) && sender.busy_with(2));
    // The client may still think that number 1 is the old one.
    assert!(sender.start(1, save, "a.save", data));
    let mut sent = Vec::new();
    sender.update(1.0, &mut |client, m| sent.push((client, m.clone())));
    assert_eq!(sent[0], (1, FileMessage::Cancel { id: 1 }));
    let ids: Vec<(u8, u8)> = sent[1..]
        .iter()
        .filter_map(|(client, m)| match m {
            FileMessage::Announce { id, .. } => Some((*client, *id)),
            _ => None,
        })
        .collect();
    assert_eq!(ids, [(2, 1), (1, 2)]);
}

#[test]
fn nonsense_is_refused() {
    let mut receiver = FileReceiver::default();
    let mut answers = Vec::new();
    let announce = |id, size| FileMessage::Announce {
        id,
        kind: FileKind::Submarine,
        size,
        name: "x".to_owned(),
    };
    receiver.take(announce(1, MAX_SIZE + 1), 1.0, &mut answers);
    assert_eq!(answers, [(FileRequest::Cancel { id: 1 }, true)]);
    assert!(receiver.current().is_none());
    answers.clear();
    let data = |id, offset, n| FileMessage::Data {
        id,
        offset,
        bytes: vec![0; n],
    };
    receiver.take(data(4, 0, 10), 1.0, &mut answers);
    assert_eq!(answers, [(FileRequest::Cancel { id: 4 }, true)]);
    // More than announced.
    receiver.take(announce(2, 5), 1.0, &mut answers);
    let news = receiver.take(data(2, 0, 10), 1.0, &mut answers);
    assert_eq!(
        news,
        Some(FileNews::Failed {
            name: "x".to_owned()
        })
    );
    // Early chunks do not pile up without end.
    receiver.take(announce(3, 1_000_000), 1.0, &mut answers);
    for i in 1..200 {
        receiver.take(data(3, i * 1000, 1000), 1.0, &mut answers);
    }
    assert_eq!(receiver.transfers[0].early.len(), MAX_EARLY);
}

/// A mod goes from file to file, and only while the client wants mods.
#[test]
fn mods_are_not_kept_in_memory() {
    let folder = std::env::temp_dir().join(format!("abyssal-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    let data: Vec<u8> = (0..40_123u32).map(|i| (i * 7 % 251) as u8).collect();
    let from = folder.join("from.gz");
    std::fs::write(&from, &data).expect("writes");
    let open = || File::open(&from).expect("opens");
    let run = |receiver: &mut FileReceiver, sender: &mut FileSender| {
        let mut now = 1.0;
        while sender.count() > 0 && now < 60.0 {
            now += STEP;
            let (mut line, mut answers, mut news) = (Vec::new(), Vec::new(), None);
            sender.update(now, &mut |_, m| line.push(m.clone()));
            for m in line {
                news = receiver.take(m, now, &mut answers).or(news);
            }
            for (answer, _) in answers {
                match answer {
                    FileRequest::Progress { id, expects, seen } => {
                        sender.progress(1, id, expects, seen, now);
                    }
                    FileRequest::Cancel { id } => sender.cancel(1, id),
                    FileRequest::Want { .. } => {}
                }
            }
            if news.is_some() {
                return news;
            }
        }
        None
    };
    let (mut sender, mut receiver) = (FileSender::default(), FileReceiver::default());
    let name = "Local_x.barodir.gz";
    assert!(sender.start_file(1, FileKind::Mod, name, open(), data.len()));
    assert!(sender.sends(1, FileKind::Mod, name) && !sender.sends(2, FileKind::Mod, name));
    assert_eq!(run(&mut receiver, &mut sender), None, "nobody wants it");
    assert_eq!(sender.count(), 0);

    let to = folder.join("mods");
    receiver.store_mods_in(Some(to.clone()));
    assert!(sender.start_file(1, FileKind::Mod, name, open(), data.len()));
    let news = run(&mut receiver, &mut sender);
    let Some(FileNews::Stored { path, .. }) = news else {
        panic!("{news:?}");
    };
    assert_eq!(path.parent(), Some(to.as_path()));
    assert!(std::fs::read(&path).expect("the file") == data);
    std::fs::remove_file(&path).expect("removes");

    // The file is shorter than it was: the client hears that it does not come, and nothing
    // is left lying about.
    assert!(sender.start_file(1, FileKind::Mod, name, open(), data.len() + 5000));
    let mut now = 100.0;
    let mut gone = false;
    while !gone && now < 160.0 {
        now += STEP;
        let (mut line, mut answers) = (Vec::new(), Vec::new());
        sender.update(now, &mut |_, m| line.push(m.clone()));
        for m in line {
            gone |= matches!(
                receiver.take(m, now, &mut answers),
                Some(FileNews::Failed { .. })
            );
        }
        for (answer, _) in answers {
            if let FileRequest::Progress { id, expects, seen } = answer {
                sender.progress(1, id, expects, seen, now);
            }
        }
    }
    assert!(gone);
    assert_eq!(std::fs::read_dir(&to).expect("the folder").count(), 0);

    receiver.refuse_saves = true;
    let mut answers = Vec::new();
    let save = FileMessage::Announce {
        id: 9,
        kind: FileKind::CampaignSave,
        size: 5,
        name: "a.save".to_owned(),
    };
    receiver.take(save, now, &mut answers);
    assert_eq!(answers, [(FileRequest::Cancel { id: 9 }, true)]);
    std::fs::remove_dir_all(&folder).expect("removes");
}
