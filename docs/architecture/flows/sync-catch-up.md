# Flow: catching up after being offline

**Status:** the planner and responder are implemented in `firl-engine` (`sync.rs`, since 1.8), driven by the simulator in `firl-prototype` and, over a real `Transport`, by `firl-node` (`Node::begin_sync` / `on_sync_reply`, `driver::Driver::sync`; fast track, ADR 0033); over a byte pipe (Bluetooth) with `firl_ports::PipeTransport`, tested in memory only (roadmap 2.2, ADR 0044).
**Modules:** `firl-node`, `firl-engine` (sync planner), `firl-protocol` (frames), `firl-rules` (validation), `firl-ports` (Transport, Store).

```mermaid
sequenceDiagram
    participant C as Carol (waking up)
    participant B as Bob (40 ms)
    participant A as Alice (180 ms)
    C->>B: Summary request (my version vector)
    C->>A: Summary request (my version vector)
    B-->>C: Bob's summary: version vector + membership heads (arrives first)
    C->>B: Fetch gaps Bob has (up to each membership head first)
    A-->>C: Alice's summary
    C->>A: Fetch gaps only Alice has
    B-->>C: records (protocol frames)
    A-->>C: records (protocol frames)
    C->>C: decode frames (version first), verify signatures + policies, append to log, emit events
```

## Steps
1. Carol pings every reachable member with her **version vector** (highest record number per author).
2. Replies are handled in arrival order. For each gap, she asks the **first responder that has it** (ADR 0018).
3. **Membership changes are fetched before anything else** (ADR 0028): each summary also gives, per author, the number of their latest message that changes membership or keys, and the planner asks for each author's range up to that number before the rest.
4. If a phone stops answering, its unfinished gaps go to the next responder that has them.
   Planning is bounded (K47, ADR 0052): one summary plans at most 2,000 of each author's messages beyond what Carol holds, and 20,000 in all. Once every member was asked and every fetch answered, `firl-node` asks the planner for the next window (`Planner::next_window`) from the summaries of the phones that haven't failed, until nothing is left. A summary claiming 2^60 messages costs no more than an honest one; the claimant fails as soon as it doesn't deliver, and its claims are dropped.
5. Records arrive as `firl-protocol` frames. Each is decoded strictly (`from_frame`: version supported, right kind, canonical bytes; ADR 0020), then given to `firl_rules::Group::insert` (ADR 0022). Bad signatures, equivocations and unsupported versions are refused and fetched elsewhere (`newer_peer_is_skipped_and_data_fetched_elsewhere`). A correctly signed record that breaks a rule is **stored but void**: it counts as received (everyone keeps the same log), it just has no effect. Records dated more than 5 minutes ahead of Carol's clock are held back until their time, so they don't spread or drag her times forward (`admit`, K29). Records whose dependencies haven't arrived wait in `pending`, at most 1,000 per author and 5,000 per group (`firl_engine::sync::admit`, K4); beyond that they are left missing and fetched again by a later sync, without blaming the peer.
6. A phone refused by a member (`Denied`) gets, if it was ever named in the group, the signed messages that put it out (ADR 0029). It inserts them like any message (`learn_exit`); if its own copy now shows it out, the app tells the user (K5). Strangers get nothing.
7. Every reply (summary, messages, refusal) is sealed to Carol over her pairwise Olm session with the responder (`seal_reply` / `open_reply`, ADR 0030), so relays and passing phones see none of the group's log, membership included (K23). A member with no pairwise session can't answer; Carol uses the others.
8. After each sync the phone re-posts any revocation it holds into groups where it now applies (e.g. someone it unfriended was just added).
9. Over the network (`firl-node`, ADR 0033) every request is one stream to the member's certified endpoint: Carol's `EndpointCert`, then `Ask { group, request }`; the answer is `Reply { group, sealed }`. A member that posts something pokes the others (`Poke { group }`); a poked phone syncs that group with the poker and the members it knows (that is also how a newly added member first gets the group). The responder saves its moved Olm state before the reply leaves (K32), and Carol saves what she received in the same step. `firl-node` sends the requests of one sync side by side (`SyncRun::start` / `Node::on_answer`, K38): every member's summary at once, then fetches, one request per member at a time, each answer handled as it arrives; a member out of reach costs one timeout, not one each, and holds up nobody else's messages. `Driver::step` likewise serves its pokers, delivery checks and outboxes side by side.
10. A poke ("something new in this group") that doesn't get through is tried again after 2 s, then at doubling waits up to 30 s, for as long as both are active members. If the poke arrived but the poker can't be reached for the sync, the receiver retries a sync with that poker the same way. Retries run apart from the rest (`Driver::retry`), contacts side by side, so someone out of reach doesn't delay the others. For groups the two don't share (a new invitation, or made up), at most 8 per contact are retried, for a day. A restarted phone pokes everyone once, since waiting retries aren't saved. Before syncing with the poker, a phone delivers what waits for them in its outbox: right after a meeting that may be the Hello, and without it the poker has no session to seal the reply with and refuses.
11. Over a byte pipe (Bluetooth, ADR 0044) the exchange is the same: `PipeTransport` opens one pipe per request and writes `firl/1`, the cert and the request, cut into chunks of the link's MTU; the other phone's `serve_pipe` joins them, refuses garbage, oversize lengths and pipes closed mid-message before reading on, hands the frames to its `Driver` with the endpoint the link authenticated, and writes the answer back the same way. Nothing above the transport changes.
