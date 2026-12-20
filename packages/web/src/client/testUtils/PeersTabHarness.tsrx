import { track } from "ripple";
import type { PeerSession } from "../api-contracts.mts";
import { PeersTab } from "../components/PeersTab.tsrx";

/**
 * Test-only host for `PeersTab`.
 *
 * The tab is presentational: it reports the name the operator chose and leaves
 * the request — and the re-read that follows it — to its host. This harness
 * plays that host with a tracked list, so a test can observe the row changing
 * after a rename without remounting the tab.
 */

export type RenameCall = { peerId: string; label: string | null };

let calls: RenameCall[] = [];

export function recordedRenames(): RenameCall[] {
  return calls;
}

export function resetRecordedRenames(): void {
  calls = [];
}

export function PeersTabHarness({
  initialPeers,
  failRename,
}: {
  initialPeers: PeerSession[];
  failRename?: string;
}) @{
  const peers = track<PeerSession[]>(initialPeers);

  async function rename(peerId: string, label: string | null) {
    calls.push({ peerId, label });
    if (failRename) throw new Error(failRename);
    peers.value = peers.value.map((peer) =>
      peer.peerId === peerId
        ? { ...peer, displayName: label ?? undefined }
        : peer,
    );
  }

  <PeersTab
    peers={peers}
    peersLoading={false}
    peersError={null}
    trustPeers={[]}
    shareNames={{}}
    onRevokePeer={() => {}}
    onRenamePeer={rename}
    onSetNewSpaceDefault={async () => {}}
    onRevokeBundle={async () => {}}
  />
}
