// Mosh: the mobile shell
// Copyright 2012 Keith Winstein
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.
//
// In addition, as a special exception, the copyright holders give
// permission to link the code of portions of this program with the
// OpenSSL library under certain conditions as described in each
// individual source file, and distribute linked combinations including
// the two.
//
// You must obey the GNU General Public License in all respects for all
// of the code used other than OpenSSL. If you modify file(s) with this
// exception, you may extend this exception to your version of the
// file(s), but you are not obligated to do so. If you do not wish to do
// so, delete this exception statement from your version. If you delete
// this exception statement from all source files in the program, then
// also delete it here.
// Ported from: (none; end-to-end check of proto, compressor and fragment layers)

//! Protocol buffers, zlib compression, and fragmentation round trips.

use mosh_network::prost::Message as _;
use mosh_network::proto::{client_buffers, host_buffers, transport_buffers};
use mosh_network::transport::compressor::{compress_str, uncompress_str, BUFFER_SIZE};
use mosh_network::transport::transportfragment::{Fragment, FragmentAssembly, Fragmenter};
use mosh_network::{Connection, CryptoError, Error, Message, Nonce, Session, State, Transport};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

fn unhex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn instruction_wire_format() {
    /* TransportBuffers::Instruction with every field set; the expected bytes
    are the proto2 encoding in field-number order, as C++ protobuf emits it */
    let inst = transport_buffers::Instruction {
        protocol_version: Some(2),
        old_num: Some(1),
        new_num: Some(300),
        ack_num: Some(0),
        throwaway_num: Some(u64::MAX),
        diff: Some(b"ab".to_vec()),
        chaff: Some(Vec::new()),
    };
    let bytes = inst.encode_to_vec();
    assert_eq!(
        bytes,
        unhex("0802 1001 18ac02 2000 28ffffffffffffffffff01 32026162 3a00")
    );
    assert_eq!(
        transport_buffers::Instruction::decode(bytes.as_slice()).unwrap(),
        inst
    );

    /* absent fields are not encoded and read back as defaults */
    let empty = transport_buffers::Instruction::default();
    assert!(empty.encode_to_vec().is_empty());
    assert_eq!(empty.old_num(), 0);
    assert_eq!(empty.diff(), b"");

    /* unknown field 9 (length-delimited) is skipped on decode */
    let mut with_unknown = bytes.clone();
    with_unknown.extend_from_slice(&unhex("4a03 78797a"));
    with_unknown.splice(0..0, unhex("4a00"));
    assert_eq!(
        transport_buffers::Instruction::decode(with_unknown.as_slice()).unwrap(),
        inst
    );

    /* HostBuffers: extensions 2, 3, 7 inside a HostMessage */
    let host = host_buffers::HostMessage {
        instruction: vec![
            host_buffers::Instruction {
                hostbytes: Some(host_buffers::HostBytes {
                    hoststring: Some(b"hi".to_vec()),
                }),
                resize: None,
                echoack: None,
                scrolledlines: None,
                screenmode: None,
                selectionrepeats: None,
                keyboardmode: None,
                notifications: None,
            },
            host_buffers::Instruction {
                hostbytes: None,
                resize: Some(host_buffers::ResizeMessage {
                    width: Some(80),
                    height: Some(24),
                }),
                echoack: Some(host_buffers::EchoAck {
                    echo_ack_num: Some(5),
                }),
                scrolledlines: None,
                screenmode: None,
                selectionrepeats: None,
                keyboardmode: None,
                notifications: None,
            },
        ],
    };
    let bytes = host.encode_to_vec();
    assert_eq!(
        bytes,
        unhex("0a06 1204 22026869 0a0a 1a04 28503018 3a02 4005")
    );
    assert_eq!(
        host_buffers::HostMessage::decode(bytes.as_slice()).unwrap(),
        host
    );

    /* the same with an unknown field 15 inside an Instruction (fields 9 to 14
    are mosh-rs's or reserved for it) and an unknown field 9
    inside HostMessage */
    let with_unknown = unhex("0a0a 1204 22026869 7a02 0102 0a0a 1a04 28503018 3a02 4005 4a01 ff");
    assert_eq!(
        host_buffers::HostMessage::decode(with_unknown.as_slice()).unwrap(),
        host
    );

    /* ClientBuffers: extensions 2 and 3 */
    let user = client_buffers::UserMessage {
        instruction: vec![
            client_buffers::Instruction {
                keystroke: Some(client_buffers::Keystroke {
                    keys: Some(b"ls\r".to_vec()),
                }),
                resize: None,
                capabilities: None,
            },
            client_buffers::Instruction {
                keystroke: None,
                resize: Some(client_buffers::ResizeMessage {
                    width: Some(132),
                    height: Some(-1),
                }),
                capabilities: None,
            },
        ],
    };
    let bytes = user.encode_to_vec();
    assert_eq!(
        bytes,
        unhex("0a07 1205 2203 6c730d 0a10 1a0e 288401 30ffffffffffffffffff01")
    );
    assert_eq!(
        client_buffers::UserMessage::decode(bytes.as_slice()).unwrap(),
        user
    );
    let mut with_unknown = unhex("0a0b 4a02 aabb 1205 2203 6c730d");
    with_unknown.extend_from_slice(&unhex("0a10 1a0e 288401 30ffffffffffffffffff01"));
    assert_eq!(
        client_buffers::UserMessage::decode(with_unknown.as_slice()).unwrap(),
        user
    );
}

#[test]
fn compressor_round_trip() {
    let mut rng = StdRng::seed_from_u64(1);
    let mut random = vec![0u8; 1 << 20];
    rng.fill_bytes(&mut random);
    let inputs: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"a".to_vec(),
        b"\x1b[H\x1b[2J".repeat(1000),
        random,
        vec![0u8; BUFFER_SIZE],
    ];
    for input in &inputs {
        let c = compress_str(input).unwrap();
        assert_eq!(
            &uncompress_str(&c).unwrap(),
            input,
            "round trip of {} bytes",
            input.len()
        );
        /* bytes after the zlib stream are ignored, as zlib's uncompress() does */
        let mut trailing = c.clone();
        trailing.extend_from_slice(b"junk");
        assert_eq!(&uncompress_str(&trailing).unwrap(), input);
        /* truncated input is rejected */
        assert!(
            uncompress_str(&c[..c.len() - 1]).is_err(),
            "truncated stream accepted"
        );
    }
    /* output larger than the 4 MiB buffer is rejected */
    let too_big = compress_str(&vec![0u8; BUFFER_SIZE + 1]).unwrap();
    assert!(
        uncompress_str(&too_big).is_err(),
        "oversize output accepted"
    );
    /* garbage is rejected */
    assert!(uncompress_str(b"not zlib at all").is_err());
}

#[test]
fn compressor_output_matches_upstream() {
    /* Two Instructions the C++ mosh-server (master decd9b7) sent on a stream
    of "stream line N TIME" lines, and the bytes its compress() returned for
    them (zlib 1.3, captured by an LD_PRELOAD wrapper around compress()): the
    session's first frame, and a frame that scrolls four lines. compress_str
    must return the same bytes, not only something that decompresses. A
    different deflate implementation (zlib-rs, whose level 6 is zlib-ng's
    deflate_medium) made these frames 2-3 bytes larger, about 2% of the
    stream's server-to-client bytes. */
    let cases = [
        (
            "0802100218032002280232e1020ade0212db0222d80273747265616d206c696e65203220313739363736303631352e36
             38393930341b5b3f32356c0d0a73747265616d206c696e65203320313739363736303631352e3730303339370d0a7374
             7265616d206c696e65203420313739363736303631352e3731303537320d0a73747265616d206c696e65203520313739
             363736303631352e3732303735310d0a73747265616d206c696e65203620313739363736303631352e3733303933390d
             0a73747265616d206c696e65203720313739363736303631352e3734313131320d0a73747265616d206c696e65203820
             313739363736303631352e3735313238320d0a73747265616d206c696e65203920313739363736303631352e37363134
             35320d0a73747265616d206c696e6520313020313739363736303631352e3737313633320d0a73747265616d206c696e
             6520313120313739363736303631352e3738313831380d0a1b5b3f3235683a0c902553c80845915c9bbb80ab",
            "789c5dd0bd090241108661189363f1408c049345108c6466ff66d7c4c80a0c35313850380dd4022c41634bb0041bb004
             4110ec4431ba59bef4810fde023ad06b691881f9807a43f70583271c8efb6ab5d5f5665769a38953e08081fc38c494d0
             f51753e3eb5235996d3246b489257002107a361278010cb22709820016934d12b0008e88b28b2880271333900408e47c
             060885600a36172444a4df4af54fb69eb4cfc3f9a3985d96d7fbe9f605f395611a",
        ),
        (
            "080210bb0518bd0520840128bb0532cc010ac90112c60122c3011b5b306d1b5d383b3b1b5c1b5b313b3233721b5b3f32
             356c1b5b32333b31480a0a0a0a1b5b721b5b32303b314873747265616d206c696e652031333932203137393637363036
             32392e3931303130340d0a73747265616d206c696e65203133393320313739363736303632392e3932303237310d0a73
             747265616d206c696e65203133393420313739363736303632392e3933303337380d0a73747265616d206c696e652031
             33393520313739363736303632392e3934303634360d0a1b5b3f3235683a0c59b471f3a6b6cb6339be3615",
            "789ce36012d8cd2ab19755a185516337abd11946ae938c42c718950e334a471be44ac75a585b4bc748471b5a1b191749
             47db1b99e648471b195b1b7a700181743450ccc800c82b2e294a4dcc55c8c9cc4b553034b634523034b7343337333033
             b2d4b33434303430e1e54253638ca2c6c8c0c8dc10438d098a1a630363730b0c35a6286a4c0ccc4ccc78b9c04ecdb0e2
             89dc52f879d9b6d3c996fbcc44010d5f3cd0",
        ),
    ];
    for (input, upstream) in cases {
        let (input, upstream) = (unhex(input), unhex(upstream));
        assert_eq!(
            compress_str(&input).unwrap(),
            upstream,
            "compress_str of a {}-byte instruction differs from upstream's compress()",
            input.len()
        );
    }
}

/// The fragment MTU a client over IPv4 uses (TransportSender::send_in_fragments).
fn fragment_mtu() -> usize {
    let conn = Connection::new_client("AAAAAAAAAAAAAAAAAAAAAA", "127.0.0.1", "60001").unwrap();
    (conn.get_mtu() - Connection::ADDED_BYTES - Session::ADDED_BYTES as i32) as usize
}

fn instruction(rng: &mut StdRng, num: u64, diff_len: usize) -> transport_buffers::Instruction {
    let mut diff = vec![0u8; diff_len];
    rng.fill_bytes(&mut diff); /* incompressible, so the diff length sets the fragment count */
    transport_buffers::Instruction {
        protocol_version: Some(2),
        old_num: Some(num),
        new_num: Some(num + 1),
        ack_num: Some(num),
        throwaway_num: Some(num),
        diff: Some(diff),
        chaff: Some(vec![7u8; (num % 17) as usize]),
    }
}

#[test]
fn fragment_round_trip() {
    let mtu = fragment_mtu();
    assert_eq!(mtu, 1280 - 28 - 12 - 16);
    let mut rng = StdRng::seed_from_u64(2);
    let mut fragmenter = Fragmenter::new();
    let mut assembly = FragmentAssembly::new();

    for (n, size) in [0, 1, mtu - 1, mtu, 10 * mtu].into_iter().enumerate() {
        let inst = instruction(&mut rng, n as u64, size);
        let frags = fragmenter.make_fragments(&inst, mtu).unwrap();
        let expected_count = size / (mtu - Fragment::FRAG_HEADER_LEN) + 1;
        assert!(
            frags.len() == expected_count || frags.len() == expected_count + 1,
            "size {size}: {} fragments",
            frags.len()
        );
        for (i, f) in frags.iter().enumerate() {
            let wire = f.tostring();
            assert!(wire.len() <= mtu, "fragment longer than MTU");
            /* header: u64 id BE, then u16 fragment number BE with the top bit = final */
            assert_eq!(wire[0..8], f.id.to_be_bytes());
            let num = u16::from_be_bytes([wire[8], wire[9]]);
            assert_eq!(num & 0x7fff, i as u16);
            assert_eq!(num & 0x8000 != 0, i == frags.len() - 1);
            assert_eq!(&Fragment::from_bytes(&wire).unwrap(), f);
        }

        /* deliver over the wire format in reverse order; every fragment but the
        completing one (fragment 0) is delivered twice, and the first one again
        just before the end */
        let received: Vec<Fragment> = frags
            .iter()
            .rev()
            .map(|f| Fragment::from_bytes(&f.tostring()).unwrap())
            .collect();
        let (completing, rest) = received.split_last().expect("at least one fragment");
        let mut deliveries: Vec<&Fragment> = rest.iter().flat_map(|f| [f, f]).collect();
        if let Some(first) = rest.first() {
            deliveries.push(first);
        }
        deliveries.push(completing);
        let mut done = 0;
        for f in deliveries {
            if assembly.add_fragment(f).unwrap() {
                done += 1;
                assert_eq!(assembly.get_assembly().unwrap(), inst, "size {size}");
            }
        }
        assert_eq!(done, 1, "size {size}: assembled {done} times");

        /* a late duplicate of the completing fragment: upstream starts a new
        assembly, which completes again only for a one-fragment instruction
        (Transport::recv then drops it because new_num is already known) */
        let again = assembly.add_fragment(completing).unwrap();
        assert_eq!(again, frags.len() == 1, "size {size}: late duplicate");
        if again {
            assert_eq!(assembly.get_assembly().unwrap(), inst);
        }
        println!("size {size}: {} fragments", frags.len());
    }

    /* in order, with an unrelated stale fragment in between that starts a new id */
    let inst = instruction(&mut rng, 100, 3 * mtu);
    let frags = fragmenter.make_fragments(&inst, mtu).unwrap();
    assert!(frags.len() >= 3);
    let mut assembly = FragmentAssembly::new();
    assert!(!assembly.add_fragment(&frags[0]).unwrap());
    assert!(!assembly.add_fragment(&frags[1]).unwrap());
    for f in &frags {
        if assembly.add_fragment(f).unwrap() {
            assert_eq!(assembly.get_assembly().unwrap(), inst);
        }
    }

    /* a retransmission of the same instruction keeps its id; a new one gets the next id */
    let again = fragmenter.make_fragments(&inst, mtu).unwrap();
    assert_eq!(again[0].id, frags[0].id);
    let next = fragmenter
        .make_fragments(&instruction(&mut rng, 101, 1), mtu)
        .unwrap();
    assert_eq!(next[0].id, frags[0].id + 1);
}

/// Malformed input from a peer that holds the key: upstream aborts the
/// process; mosh-rs returns an error and drops it (PLAN.md section 9 item 8).
#[test]
fn malformed_fragments_are_errors() {
    /* a fragment shorter than its 10-byte header */
    assert!(Fragment::from_bytes(&[0, 0, 0, 0]).is_err());
    assert!(Fragment::from_bytes(&[0; 9]).is_err());
    assert_eq!(Fragment::from_bytes(&[0; 10]).unwrap().contents, b"");

    /* a duplicate of fragment 0 with different contents */
    let mut assembly = FragmentAssembly::new();
    assert!(!assembly
        .add_fragment(&Fragment::new(1, 0, false, b"a".to_vec()))
        .unwrap());
    assert!(assembly
        .add_fragment(&Fragment::new(1, 0, false, b"b".to_vec()))
        .is_err());

    /* final fragment 2 after non-final fragment 5 of the same instruction */
    let mut assembly = FragmentAssembly::new();
    assert!(!assembly
        .add_fragment(&Fragment::new(2, 5, false, b"x".to_vec()))
        .unwrap());
    assert!(assembly
        .add_fragment(&Fragment::new(2, 2, true, b"y".to_vec()))
        .is_err());

    /* the assembly still works after an error */
    let mtu = fragment_mtu();
    let inst = instruction(&mut StdRng::seed_from_u64(3), 7, 10);
    let frags = Fragmenter::new().make_fragments(&inst, mtu).unwrap();
    assert!(assembly.add_fragment(&frags[0]).unwrap());
    assert_eq!(assembly.get_assembly().unwrap(), inst);

    /* a valid zlib stream wrapping bytes that are not a protobuf
    (field 1, length 5, but only one byte follows) */
    let garbage = compress_str(b"\x0a\x05x").unwrap();
    let mut assembly = FragmentAssembly::new();
    assert!(assembly
        .add_fragment(&Fragment::new(3, 0, true, garbage))
        .unwrap());
    assert!(assembly.get_assembly().is_err());

    /* not zlib at all */
    assert!(assembly
        .add_fragment(&Fragment::new(4, 0, true, b"junk".to_vec()))
        .unwrap());
    assert!(assembly.get_assembly().is_err());

    /* Session::decrypt on more than RECEIVE_MTU bytes of ciphertext */
    let key = mosh_network::Base64Key::from_printable("AAAAAAAAAAAAAAAAAAAAAA").unwrap();
    let session = Session::new(key);
    assert!(session
        .decrypt(&vec![0u8; 8 + Session::RECEIVE_MTU + 1])
        .is_err());
    let mut enc = Session::new(key);
    let wire = enc
        .encrypt(&Message::new(Nonce::new(1), vec![1, 2, 3, 4]))
        .unwrap();
    assert_eq!(session.decrypt(&wire).unwrap().text, vec![1, 2, 3, 4]);
}

/// A state with no content, enough to drive `Transport::recv`.
#[derive(Clone, PartialEq, Default)]
struct Empty;

impl State for Empty {
    fn diff_from(&self, _existing: &Empty) -> Vec<u8> {
        Vec::new()
    }
    fn init_diff(&self) -> Vec<u8> {
        Vec::new()
    }
    fn apply_string(&mut self, _diff: &[u8]) -> Result<(), CryptoError> {
        Ok(())
    }
    fn subtract(&mut self, _prefix: &Empty) {}
    fn reset_input(&mut self) {}
    fn compare(&self, _other: &Empty) -> bool {
        false
    }
}

/// `Transport::recv` on the next datagram, waiting up to 2 s for it to arrive.
fn recv_next(server: &mut Transport<Empty, Empty>) -> Result<(), Error> {
    let start = std::time::Instant::now();
    loop {
        match server.recv() {
            Err(Error::Network(e)) if e.function == "No packet received" => {
                assert!(start.elapsed().as_secs() < 2, "datagram never arrived");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            r => return r,
        }
    }
}

/// The same malformed input, sent by a peer with the key to a real server
/// `Transport` over loopback: every case is an `Err` from `recv`, and the
/// server keeps working afterwards.
#[test]
fn malformed_packets_through_transport() {
    let mut server: Transport<Empty, Empty> =
        Transport::new_server(&Empty, &Empty, Some("127.0.0.1"), None).unwrap();
    let port = server.port().unwrap();
    let mut peer = Connection::new_client(&server.get_key(), "127.0.0.1", &port).unwrap();
    let mtu = fragment_mtu();
    let mut fragmenter = Fragmenter::new();
    let mut send_inst = |peer: &mut Connection, old: u64, new: u64, throwaway: u64| {
        let inst = transport_buffers::Instruction {
            protocol_version: Some(2),
            old_num: Some(old),
            new_num: Some(new),
            ack_num: Some(0),
            throwaway_num: Some(throwaway),
            diff: Some(Vec::new()),
            chaff: Some(Vec::new()),
        };
        for f in fragmenter.make_fragments(&inst, mtu).unwrap() {
            peer.send(&f.tostring()).unwrap();
        }
    };

    /* 4-byte fragment */
    peer.send(&[1, 2, 3, 4]).unwrap();
    assert!(matches!(recv_next(&mut server), Err(Error::Crypto(_))));

    /* conflicting duplicate */
    peer.send(&Fragment::new(9, 0, false, b"a".to_vec()).tostring())
        .unwrap();
    assert!(recv_next(&mut server).is_ok());
    peer.send(&Fragment::new(9, 0, false, b"b".to_vec()).tostring())
        .unwrap();
    assert!(matches!(recv_next(&mut server), Err(Error::Crypto(_))));

    /* final fragment 2 after non-final fragment 5 */
    peer.send(&Fragment::new(10, 5, false, b"x".to_vec()).tostring())
        .unwrap();
    assert!(recv_next(&mut server).is_ok());
    peer.send(&Fragment::new(10, 2, true, b"y".to_vec()).tostring())
        .unwrap();
    assert!(matches!(recv_next(&mut server), Err(Error::Crypto(_))));

    /* zlib around bytes that are not a protobuf */
    let garbage = compress_str(b"\x0a\x05x").unwrap();
    peer.send(&Fragment::new(11, 0, true, garbage).tostring())
        .unwrap();
    assert!(matches!(recv_next(&mut server), Err(Error::Crypto(_))));

    /* throwaway_num above every received state (only state 0 exists) */
    send_inst(&mut peer, 0, 1, 5);
    assert!(matches!(recv_next(&mut server), Err(Error::Crypto(_))));
    assert_eq!(server.get_remote_state_num(), 0);

    /* a valid instruction is still accepted */
    send_inst(&mut peer, 0, 1, 0);
    assert!(recv_next(&mut server).is_ok());
    assert_eq!(server.get_remote_state_num(), 1);
}
