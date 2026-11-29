# Revision 7 model: work in progress

`REV7` is an experimental ruleset, not a finished specification or production implementation.
The initial device set and devices added directly by the recovery key may vote on
device revocations. Ordinary added devices may use the model but cannot request,
cosign, or confirm a revocation. Self-confirmation is disabled. `reset` authorized
by recovery establishes its resulting active devices as trusted.

Concurrent independent Add operations by distinct currently authorized devices
retain the previous device set and put the additions in pending_adds. Approval
and release of pending additions are not yet implemented.

New snapshots omit the contents of deleted remote messages. Access to an older
snapshot remains possible (the strict expected-failure test records this), and
recovery of omitted text after a revocation is not implemented.

Recovery now discards revocations from a noncanonical branch instead of
silently applying them. This also discards legitimate concurrent revocations;
the user must be warned and the legitimate revocation must be repeated. This
only covers recovery-branch selection, not the general causal authorization
problem or every combination of conflicting recovery operations.

Unresolved: two-trusted-device approval for promoting an ordinary device;
general causal authorization of operations by revoked devices; bounded trash and
snapshot handling; all other revision 7 findings. In particular,
passing the existing REV6/FIXED suite does not validate these guarantees. This is
not a complete design and must not be used as a production security mechanism.
