import { render } from "preact";
import { App } from "./app";
import { detectTransport } from "./transport";

render(<App rpc={detectTransport()} />, document.getElementById("app")!);
