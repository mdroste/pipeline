/**
 * Local models for the app fixture. Ollama runs, LM Studio is closed, and one
 * file belongs to another tool. Nothing is contacted: setting up the engine and
 * downloading only count up. `?engine=1` starts with Pipeline's engine set up,
 * and `?crashed=1` as after a restart that a model may have caused.
 */
import type {
  HubListing,
  HubPage,
  LocalDownload,
  LocalModel,
  LocalOverview,
  LocalSource,
} from "../src/lib/localModels";

const model = (
  id: string,
  name: string,
  bytes: number,
  longest: number,
  more: Partial<LocalModel> = {},
): LocalModel => ({
  id,
  name,
  bytes,
  longest,
  tools: true,
  images: true,
  parameters: null,
  window: null,
  elsewhere: null,
  ...more,
});

const SMALL = "Qwen/Qwen3-0.6B-GGUF";

export function localModelsFixture(params: URLSearchParams) {
  const engine: LocalOverview["engine"] = {
    supported: true,
    installed: params.get("engine") === "1",
    downloadBytes: 17_906_617,
    received: null,
    loaded: null,
    interrupted: params.get("crashed") === "1" ? "Muse-Glimmer-1.5-30B" : null,
    room: 14e9,
    most: 40e9,
  };
  const downloads: LocalDownload[] = engine.installed
    ? [
        {
          model: SMALL,
          label: "Q8_0",
          pieces: [{ name: "Qwen3-0.6B-Q8_0.gguf" }],
          state: "done",
          update: false,
          bytes: 639446688,
          received: 639446688,
          job: "initial",
          revision: "a",
        },
      ]
    : [];
  const pipeline: LocalSource = {
    id: "pipeline",
    name: "Pipeline",
    state: "running",
    canStart: false,
    models: [
      model(
        `pipeline::${SMALL}/Qwen3-0.6B-Q8_0`,
        "Qwen3-0.6B Q8_0",
        639446688,
        40960,
        { images: false, room: "enough" },
      ),
      model(
        "pipeline::lmstudio-community/Muse-Glimmer-1.5-30B-GGUF/Muse-Glimmer-1.5-30B-Q4_K_M",
        "Muse-Glimmer-1.5-30B Q4_K_M",
        15686273760,
        1048576,
        { from: "LM Studio", room: "notNow" },
      ),
    ],
  };
  const others: LocalSource[] = [
    {
      id: "ollama",
      name: "Ollama",
      state: "running",
      canStart: false,
      models: [
        model("ollama::qwen3.6:latest", "qwen3.6:latest", 23938333577, 262144),
        model("ollama::gemma:2b", "gemma:2b", 1678456656, 8192, {
          tools: false,
          images: false,
        }),
        model("ollama::qwen4:480b-cloud", "qwen4:480b-cloud", 0, 262144, {
          elsewhere: "https://ollama.com:443",
        }),
      ],
    },
    {
      id: "lmstudio",
      name: "LM Studio",
      state: "stopped",
      canStart: true,
      models: [model("", "Muse-Glimmer-1.5-30B", 15686273760, 1048576)],
    },
    {
      id: "huggingface",
      name: "Hugging Face folder",
      state: "folder",
      canStart: false,
      models: [model("", "Qwen3-0.6B", 639446688, 40960, { images: false })],
    },
  ];
  const listings: HubListing[] = [
    ["Qwen/Qwen3.6-35B-A3B", 35e9, 262144, "apache-2.0", 4_810_220, false],
    ["openai/gpt-oss-20b", 20e9, 131072, "apache-2.0", 3_902_114, false],
    ["google/gemma-4-12b-it", 12e9, 131072, "gemma", 1_640_008, true],
    ["Qwen/Qwen3-0.6B-GGUF", 0.6e9, 40960, "apache-2.0", 512_900, false],
  ].map(([id, parameters, longest, license, count, gated]) => ({
    id: String(id),
    parameters: Number(parameters),
    longest: Number(longest),
    license: String(license),
    downloads: Number(count),
    gated: Boolean(gated),
    tools: true,
    updated: "2026-11-02",
  }));
  let token = false;
  const find = (args: { model: string; label: string }) =>
    downloads.find(
      (item) => item.model === args.model && item.label === args.label,
    );
  const tick = () => {
    if (engine.received !== null) {
      engine.received += 4e6;
      if (engine.received >= engine.downloadBytes) {
        engine.received = null;
        engine.installed = true;
      }
    }
    for (const item of downloads) {
      if (item.state === "waiting") item.state = "downloading";
      if (item.state !== "downloading") continue;
      item.received = Math.min(item.bytes, item.received + item.bytes / 20);
      if (item.received === item.bytes) item.state = "done";
    }
  };
  const copy = <T>(value: T): T => structuredClone(value);
  return {
    local_models_overview: (): LocalOverview =>
      copy({
        sources: engine.installed ? [pipeline, ...others] : others,
        engine,
        downloads,
        token,
      }),
    local_models_progress: () => {
      tick();
      return copy([engine, downloads]);
    },
    local_models_start: () => {
      others[1].state = "running";
      others[1].canStart = false;
      others[1].models[0].id = "lmstudio::meta/muse-glimmer-1.5";
    },
    local_engine_install: () => {
      engine.received = 0;
      return new Promise<void>((done) => {
        const wait = window.setInterval(() => {
          if (!engine.installed) return;
          window.clearInterval(wait);
          done();
        }, 200);
      });
    },
    local_engine_unload: () => {
      engine.loaded = null;
    },
    local_engine_allow_again: () => {
      engine.interrupted = null;
    },
    local_hub_search: ({ words }: { words: string }) =>
      listings.filter((one) =>
        one.id.toLowerCase().includes(words.toLowerCase()),
      ),
    local_hub_page: ({ model: id }: { model: string }): HubPage => {
      const listing = listings.find((one) => one.id === id) ?? listings[0];
      const size = (listing.parameters ?? 1e9) * 1.1;
      const versions = (
        [
          ["Q3_K_M", 0.45, "low"],
          ["Q4_K_M", 0.58, "good"],
          ["Q6_K", 0.8, "high"],
          ["Q8_0", 1.05, "high"],
          ["BF16", 2, "full"],
        ] as const
      ).map(([label, share, quality]) => ({
        label,
        bytes: size * share,
        images: false,
        quality,
      }));
      return { listing, versions, copies: [], suggested: 1 };
    },
    local_hub_token: () => {
      token = true;
    },
    local_model_download: (args: { model: string; label: string }) => {
      if (find(args)) return;
      downloads.push({
        ...args,
        pieces: [{ name: `${args.label}.gguf` }],
        state: "waiting",
        update: false,
        bytes: 12.8e9,
        received: 0,
        job: args.model + args.label,
        revision: "b",
      });
    },
    local_model_pause: (args: { job: string }) => {
      const item = downloads.find((d) => d.job === args.job);
      if (item) item.state = "paused";
    },
    local_model_resume: (args: { job: string }) => {
      const item = downloads.find((d) => d.job === args.job);
      if (item) item.state = "waiting";
    },
    local_model_remove: (args: { job: string }) => {
      const item = downloads.find((d) => d.job === args.job);
      if (item) downloads.splice(downloads.indexOf(item), 1);
    },
    local_model_updates: undefined,
    local_model_check: {
      finds: true,
      usesTools: true,
      keepsFormat: true,
      window: 32768,
    },
  };
}
