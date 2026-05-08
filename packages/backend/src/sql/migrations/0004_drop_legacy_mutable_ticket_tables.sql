-- Phase D: remove legacy mutable ticket/access tables after the event log and
-- projection caches became authoritative for issued tickets, entitlements,
-- consumer bindings, peer grants, trust, and whitelist state.
--
-- Keep joined_tickets: local joined-share history is intentionally not part of
-- this event-sourcing migration phase.

DROP TABLE IF EXISTS issued_ticket_consumers;
DROP TABLE IF EXISTS peer_grants;
DROP TABLE IF EXISTS entitlements;
DROP TABLE IF EXISTS issued_tickets;
