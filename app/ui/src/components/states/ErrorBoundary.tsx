import { Component, type ReactNode } from 'react';
import { S } from '@/lib/strings';
import { ErrorState } from './States';

/** A render error shows the designed error state instead of a blank window. */
export class ErrorBoundary extends Component<{ children: ReactNode; resetKey?: string }, { error: Error | null; key?: string }> {
  state: { error: Error | null; key?: string } = { error: null, key: this.props.resetKey };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  static getDerivedStateFromProps(props: { resetKey?: string }, state: { error: Error | null; key?: string }) {
    // Switching module / view clears the error.
    return props.resetKey !== state.key ? { error: null, key: props.resetKey } : null;
  }

  render() {
    if (this.state.error) {
      return <ErrorState title={S.common.crashTitle} error={this.state.error.message} onRetry={() => this.setState({ error: null })} className="pt-24" />;
    }
    return this.props.children;
  }
}
