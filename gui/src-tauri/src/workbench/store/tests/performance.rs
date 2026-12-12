//! Opt-in, no-model timings of the real read and serialization paths.
//! Run with cargo test --lib conversation_read_profile -- --ignored --nocapture.
use super::{super::pool, fixture};
use sha2::{Digest, Sha256};
use std::time::Instant;

#[test]
#[ignore = "local performance profile on a disposable database"]
fn conversation_read_profile() {
    let (_dir, store, _) = fixture();
    let c = store.connection().unwrap();
    let samples = std::env::var("PIPELINE_PROFILE_SAMPLES")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(5)
        .clamp(1, 1000);
    let pooled = std::env::var("PIPELINE_PROFILE_POOL").as_deref() == Ok("1");
    if pooled {
        pool::enable(store.database_path());
    }
    for (n, bindings) in [
        (0, 0),
        (1, 1),
        (5, 1),
        (20, 1),
        (200, 1),
        (1000, 2),
        (5000, 10),
        (5000, 100),
    ] {
        let id = format!("s{n}_{bindings}");
        c.execute_batch(&format!(
            "BEGIN;
             INSERT INTO sessions(id,title,created_at,updated_at) VALUES('{id}','Profile','0','0');
             WITH RECURSIVE j(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM j WHERE i<{bindings})
             INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at,retired_at)
             SELECT '{id}b'||i,'{id}','ns'||i,'{id}',i,'0',CASE WHEN i<{bindings} THEN '1' END FROM j WHERE i<={bindings};
             WITH RECURSIVE j(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM j WHERE i<{n})
             INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at,terminal_at)
             SELECT '{id}t'||i,'{id}b'||(1+(i-1)*{bindings}/{n}),'c'||i,'p'||i,'completed',printf('%06d',i),'0','1' FROM j WHERE i<={n};
             WITH RECURSIVE j(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM j WHERE i<{n}*2)
             INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at)
             SELECT '{id}m'||i,'{id}b'||(1+(i-1)*{bindings}/({n}*2)),'{id}t'||((i+1)/2),'m'||i,
             CASE WHEN i%2=0 THEN 'agentMessage' ELSE 'userMessage' END,json_object('text',printf('%01000d',i)),1,printf('%06d',i),'0' FROM j WHERE i<={n}*2;
             COMMIT;"
        )).unwrap();
        let mut times = Vec::new();
        let mut bytes = Vec::new();
        for pass in 0..=samples {
            let start = Instant::now();
            let snapshot = store.conversation_snapshot(&id).unwrap();
            let read = start.elapsed();
            let encoded = serde_json::to_vec(&snapshot).unwrap();
            let total = start.elapsed();
            assert_eq!(snapshot.turns.len(), n.min(500));
            assert_eq!(snapshot.items.len(), (2 * n).min(200));
            if pass == 0 {
                bytes = encoded;
            } else {
                assert_eq!(encoded, bytes);
                times.push((read.as_micros(), total.as_micros()));
            }
        }
        eprintln!(
            "turns={n} bindings={bindings} pool={pooled} bytes={} sha={:x} samples_us(read,total)={times:?}",
            bytes.len(),Sha256::digest(&bytes)
        );
    }
    if pooled {
        pool::disable(store.database_path());
    }
}

#[test]
#[ignore = "local first open on a disposable database"]
fn existing_store_open_profile() {
    let (_dir, store, _) = fixture();
    let mut times = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        let opened = super::Store::open_at(store.root_path()).unwrap();
        times.push(start.elapsed().as_micros());
        drop(opened);
    }
    eprintln!("existing_store_open_us={times:?}");
}
