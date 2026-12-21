import { defaultModules } from "@/types";
import type { Instance, InstanceInput, ModuleState } from "@/types";

export function inputFrom(instance: Instance, modules?: ModuleState, overrides: Partial<InstanceInput> = {}): InstanceInput {
  return {
    name: instance.name,
    versionId: instance.versionId,
    loader: instance.loader,
    loaderVersion: instance.loaderVersion,
    color: instance.color,
    memoryMin: instance.memoryMin,
    memoryMax: instance.memoryMax,
    resolutionWidth: instance.resolutionWidth,
    resolutionHeight: instance.resolutionHeight,
    fullscreen: instance.fullscreen,
    closeOnLaunch: instance.closeOnLaunch,
    javaPath: instance.javaPath,
    javaMajor: instance.javaMajor,
    jvmArguments: instance.jvmArguments,
    serverAddress: instance.serverAddress,
    modules: modules ?? instance.modules ?? defaultModules,
    graphicsMode: instance.graphicsMode ?? "auto",
    ...overrides,
  };
}
