import { Component, type ReactNode } from "react";
import ReportIssueLink from "./ReportIssueLink";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
export default class ResearchReaderBoundary extends Component<
  { children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? (
      <Notice
        tone="error"
        role="alert"
        className="m-4"
        title="Couldn't show this document."
        action={
          <Button size="sm" onClick={() => this.setState({ failed: false })}>
            Retry
          </Button>
        }
      >
        The conversation and other project tools are still available.{" "}
        <ReportIssueLink />
      </Notice>
    ) : (
      this.props.children
    );
  }
}
