import { meetings } from "./calendar";
self.onmessage = ({ data }) => {
  try {
    self.postMessage(meetings(data.text, Date.now(), data.busy));
  } catch {
    self.postMessage(null);
  }
};
