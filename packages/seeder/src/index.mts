import path from "node:path";
import dotenv from "dotenv";
import { Seeder } from "./Seeder.mts";

function loadEnv() {
  dotenv.config({ path: path.resolve(process.cwd(), ".env.example") });
  const peerIdString = process.env.SEEDER_PEER_ID;
  if (!peerIdString || peerIdString.length !== 20) {
    throw new Error("SEEDER_PEER_ID must be a 20 char ASCII string");
  }
  if (Array.from(peerIdString).some((c) => c.charCodeAt(0) >= 256)) {
    throw new Error("SEEDER_PEER_ID must contain only ASCII characters");
  }
  return Buffer.from(peerIdString, "ascii");
}

async function main() {
  const peerId = loadEnv();
  // Announce list expected to be provided externally; placeholder for now
  const announce = (process.env.TRACKER_ANNOUNCE?.split(",") ?? []).filter(Boolean);
  if (announce.length === 0) {
    console.warn("No announce URLs provided via TRACKER_ANNOUNCE env variable.");
  }
  const seeder = new Seeder(peerId, announce);
  // Seed sample files located in package-local ToSeed directory
  seeder.addSeedPath(path.resolve(process.cwd(), "ToSeed"));
  await seeder.start();
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
