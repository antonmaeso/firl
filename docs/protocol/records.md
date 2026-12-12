# Records

**Status:** draft. Fields are finalised in Phase 1 (1.3).

Every record carries a signed `version` and travels as a frame of its kind (`wire-format.md`). Frame kinds exist so far for `MetCert` (1), `GuardianCert` (2), `Approval` (3) and `Message` (4).

| Record | Signed by | Purpose |
|---|---|---|
| `MetCert` | both people | they met in person |
| `GuardianCert` | parent + child | parent supervises child |
| `Approval` / `ApprovalRevocation` | parent | approve / revoke a contact for a child |
| `GuardianshipEnd` | parent | supervision ends |
| `ContactRevocation` | either person | unfriend; the unfriender leaves shared groups |
| `GroupCreate`, `Add`, `Leave` | member | group membership |
| `RemovalVote` | member | majority vote to remove someone |
| `Message` | author | encrypted chat message, numbered per author |
| `KeyRotation` | recovery key / 3 of 5 friends / parent | old key → new key |
| `KeyRevocation` | recovery key / friends / parent / the device itself | key is dead |
| `MovedNotice` | recovery key | "how to reach me now" after recovery |
