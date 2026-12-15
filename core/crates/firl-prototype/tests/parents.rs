//! Parent / child supervision: a child can only be connected with people a
//! parent has approved, and every phone enforces it.

use firl_prototype::message::Body;
use firl_prototype::sim::Sim;
use firl_prototype::Reject;

fn not_approved(
    err: &Reject,
    child: firl_prototype::PublicId,
    contact: firl_prototype::PublicId,
) -> bool {
    *err == Reject::NotApprovedByParent { child, contact }
}

#[test]
fn child_cannot_group_with_an_unapproved_friend() {
    let mut sim = Sim::new(&["Mum", "Kid", "Sam"]);
    sim.make_guardian("Mum", "Kid");
    sim.meet("Kid", "Sam"); // they met at school, but Mum hasn't approved Sam

    let err = sim.create_group("Kid", "Friends", &["Sam"]).unwrap_err();
    assert!(not_approved(&err, sim.id("Kid"), sim.id("Sam")));

    // Mum approves Sam (she can do this later, from her own phone).
    sim.approve("Mum", "Kid", "Sam");
    assert!(sim.create_group("Kid", "Friends", &["Sam"]).is_ok());
}

#[test]
fn others_cannot_add_the_child_to_a_group_with_unapproved_people() {
    let mut sim = Sim::new(&["Mum", "Kid", "Sam", "Stranger"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Kid", "Sam", "Stranger"]);
    sim.approve("Mum", "Kid", "Sam");
    // Sam and Stranger have a group; Sam tries to add Kid.
    let g = sim.create_group("Sam", "Football", &["Stranger"]).unwrap();
    let err = sim.add_member("Sam", "Kid", g).unwrap_err();
    assert!(not_approved(&err, sim.id("Kid"), sim.id("Stranger")));

    sim.approve("Mum", "Kid", "Stranger");
    sim.add_member("Sam", "Kid", g).unwrap();
}

#[test]
fn nobody_unapproved_can_join_a_group_the_child_is_in() {
    let mut sim = Sim::new(&["Mum", "Kid", "Sam", "Stranger"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Kid", "Sam", "Stranger"]);
    sim.approve("Mum", "Kid", "Sam");
    let g = sim.create_group("Kid", "Friends", &["Sam"]).unwrap();

    let err = sim.add_member("Sam", "Stranger", g).unwrap_err();
    assert!(not_approved(&err, sim.id("Kid"), sim.id("Stranger")));
}

#[test]
fn a_hacked_app_cannot_sneak_an_unapproved_person_in() {
    let mut sim = Sim::new(&["Mum", "Kid", "Sam", "Stranger"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Kid", "Sam", "Stranger"]);
    sim.approve("Mum", "Kid", "Sam");
    let g = sim.create_group("Kid", "Friends", &["Sam"]).unwrap();

    // Sam's modified app skips the check and adds Stranger anyway.
    let stranger = sim.id("Stranger");
    let certs = sim.phone("Stranger").contacts.clone();
    let sam = sim.phone("Sam").identity.clone();
    let now = sim.now;
    let cheat = sim.phone("Sam").groups[&g]
        .forge(
            &sam,
            now,
            Body::Add {
                member: stranger,
                certs,
                guardians: vec![],
                approvals: vec![],
                recovery: vec![],
                moves: Vec::new(),
            },
        )
        .expect("software keys always sign");

    // The child's phone refuses it, because the group knows Kid is supervised.
    let kid = sim.id("Kid");
    let replica = sim.phone("Kid").groups.get_mut(&g).unwrap();
    let err = replica.insert(cheat).unwrap_err();
    assert!(not_approved(&err, kid, stranger));
    assert!(!replica.is_active(stranger));
}

#[test]
fn only_the_real_parent_can_approve() {
    let mut sim = Sim::new(&["Mum", "Kid", "Stranger"]);
    sim.make_guardian("Mum", "Kid");
    sim.meet("Kid", "Stranger");

    // The stranger signs an "approval" for themselves.
    let fake = sim
        .phone("Stranger")
        .identity
        .clone()
        .approve(sim.id("Kid"), sim.id("Stranger"), 0)
        .expect("software keys always sign");
    sim.phone("Kid").approvals.push(fake.clone());
    // And the kid tries to approve their own contact.
    let selfie = sim
        .phone("Kid")
        .identity
        .clone()
        .approve(sim.id("Kid"), sim.id("Stranger"), 0)
        .expect("software keys always sign");
    sim.phone("Kid").approvals.push(selfie);

    let err = sim
        .create_group("Kid", "Secret", &["Stranger"])
        .unwrap_err();
    assert!(matches!(err, Reject::NotApprovedByParent { .. }));
}

#[test]
fn an_approval_cannot_be_edited_to_cover_someone_else() {
    let mut sim = Sim::new(&["Mum", "Kid", "Sam", "Stranger"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Kid", "Sam", "Stranger"]);
    sim.approve("Mum", "Kid", "Sam");
    // Swap the contact in Mum's real approval from Sam to Stranger.
    let mut edited = sim.phone("Kid").approvals[0].clone();
    edited.contact = sim.id("Stranger");
    assert!(!edited.verify());
}

#[test]
fn parent_and_child_can_chat_without_approval() {
    let mut sim = Sim::new(&["Mum", "Kid"]);
    sim.make_guardian("Mum", "Kid");
    sim.meet("Mum", "Kid");
    let g = sim.create_group("Mum", "Family", &["Kid"]).unwrap();
    sim.send("Kid", g, "can I go to Sam's?");
    sim.sync("Mum", g);
    assert_eq!(sim.texts("Mum", g), vec!["Kid#1: can I go to Sam's?"]);
}

#[test]
fn either_parent_can_approve() {
    let mut sim = Sim::new(&["Mum", "Dad", "Kid", "Sam"]);
    sim.make_guardian("Mum", "Kid");
    sim.make_guardian("Dad", "Kid");
    sim.meet("Kid", "Sam");
    sim.approve("Dad", "Kid", "Sam");
    assert!(sim.create_group("Kid", "Friends", &["Sam"]).is_ok());
}

#[test]
fn adults_are_not_affected() {
    let mut sim = Sim::new(&["Alice", "Bob"]);
    sim.meet("Alice", "Bob");
    assert!(sim.create_group("Alice", "Pizza", &["Bob"]).is_ok());
}

#[test]
fn two_supervised_children_need_both_parents_approval() {
    let mut sim = Sim::new(&["Mum", "Kid", "OtherDad", "Sam"]);
    sim.make_guardian("Mum", "Kid");
    sim.make_guardian("OtherDad", "Sam");
    sim.meet("Kid", "Sam");

    sim.approve("Mum", "Kid", "Sam");
    let err = sim.create_group("Kid", "Friends", &["Sam"]).unwrap_err();
    assert!(not_approved(&err, sim.id("Sam"), sim.id("Kid")));

    sim.approve("OtherDad", "Sam", "Kid");
    assert!(sim.create_group("Kid", "Friends", &["Sam"]).is_ok());
}

#[test]
fn a_child_who_recovered_with_the_words_is_still_supervised_k72() {
    // K72 (Gate 1 review, ADR 0051): the recovered phone gets contacts,
    // group logs, and the guardian link and approvals back from Mum's (and
    // Sam's) phone, so a new group made with the child's new key knows Kid
    // is supervised and refuses someone Mum never approved.
    let mut sim = Sim::new(&["Mum", "Kid", "Sam", "Eve"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Mum", "Kid", "Sam", "Eve"]);
    sim.approve("Mum", "Kid", "Sam");
    let words = sim.recovery_words("Kid");
    sim.lose_phone("Kid");
    sim.now += 3600;
    sim.recover_from_words("Kid", &words).unwrap();
    let err = sim.create_group("Eve", "Park", &["Kid"]).unwrap_err();
    assert!(not_approved(&err, sim.id("Kid"), sim.id("Eve")));
    // Approved people still can, made with the old key.
    sim.create_group("Sam", "Football", &["Kid"]).unwrap();
    // And the recovered child, creating a group, carries the link itself.
    let err = sim.create_group("Kid", "Secret", &["Eve"]).unwrap_err();
    assert!(not_approved(&err, sim.id("Kid"), sim.id("Eve")));
}
