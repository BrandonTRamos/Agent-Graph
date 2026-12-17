import type { XYPosition } from "@xyflow/react";

export interface Source {
  file: string;
  project?: string;
}

export interface Field {
  type: "string" | "integer" | "number" | "boolean" | "object" | "array";
  title?: string;
  description?: string;
  minimum?: number;
  maximum?: number;
  enum?: unknown[];
  default?: unknown;
}

export interface Schema {
  type: "object";
  properties: Record<string, Field>;
  required?: string[];
}

export interface Step {
  id: string;
  name?: string;
  position?: Partial<XYPosition>;
  waitSeconds?: number;
  result: Record<string, unknown>;
  outputs: Schema;
  next?: {to: string}[];
}

export interface Definition {
  version: number;
  name: string;
  inputs: Schema;
  steps: Step[];
}

export interface Workflow {
  revision: string;
  definition: Definition;
  files: Record<string, string>;
}
