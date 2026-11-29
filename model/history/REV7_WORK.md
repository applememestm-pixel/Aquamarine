# Revision 7 model: work in progress

`REV7` is an experimental ruleset, not a finished specification or production implementation.
The initial device set and devices added directly by the recovery key may vote on
device revocations. Ordinary added devices may use the model but cannot request,
cosign, or confirm a revocation. Self-confirmation is disabled. `reset` authorized
by recovery establishes its resulting active devices as trusted.

Unresolved: two-trusted-device approval for promoting an ordinary device; safe
concurrent additions; causal authorization of operations by revoked devices;
bounded trash and snapshot handling; all other revision 7 findings. In particular,
passing the existing REV6/FIXED suite does not validate these guarantees. This is
not a complete design and must not be used as a production security mechanism.
