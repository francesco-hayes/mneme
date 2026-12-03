import { expect, test } from "vitest";
import {
  hostKind,
  hostNeedingApproval,
  serverUrlProblem,
  whereItRan,
} from "./notesSource";

test("hosts are this Mac, the local network, or elsewhere", () => {
  for (const host of ["localhost", "127.0.0.1", "::1", "[::1]"]) {
    expect(hostKind(host), host).toBe("loopback");
  }
  for (const host of [
    "10.1.2.3",
    "172.16.0.1",
    "172.31.255.1",
    "192.168.1.20",
    "studio.local",
  ]) {
    expect(hostKind(host), host).toBe("private");
  }
  for (const host of ["172.32.0.1", "8.8.8.8", "api.example.com", "local"]) {
    expect(hostKind(host), host).toBe("remote");
  }
});

test("plain http is allowed only on this Mac and the local network", () => {
  expect(serverUrlProblem("http://localhost:1234/v1")).toBeNull();
  expect(serverUrlProblem("http://[::1]:8080/v1")).toBeNull();
  expect(serverUrlProblem("http://192.168.1.20:1234/v1")).toBeNull();
  expect(serverUrlProblem("https://api.example.com/v1")).toBeNull();
  expect(serverUrlProblem("http://api.example.com/v1")).toContain("https://");
  expect(serverUrlProblem("ftp://example.com")).toContain("http://");
  expect(serverUrlProblem("")).toContain("address");
});

test("only a server off this Mac needs approving, by host and port", () => {
  expect(hostNeedingApproval(null)).toBeNull();
  expect(hostNeedingApproval({ kind: "list", modelId: "x" })).toBeNull();
  const server = {
    kind: "server" as const,
    model: "m",
    contextTokens: 1,
    hasApiKey: false,
  };
  expect(
    hostNeedingApproval({ ...server, baseUrl: "http://localhost:1234/v1" }),
  ).toBeNull();
  expect(
    hostNeedingApproval({ ...server, baseUrl: "http://studio.local:1234/v1" }),
  ).toBe("studio.local:1234");
});

test("where enhanced notes were made", () => {
  expect(whereItRan({ ranOn: "this-mac", model: "Qwen3.5 4B" })).toBe(
    "Enhanced on this Mac with Qwen3.5 4B",
  );
  expect(whereItRan({ ranOn: "api.example.com", model: "m-1" })).toBe(
    "Enhanced by api.example.com with m-1",
  );
});
