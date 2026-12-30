import { Component, type ReactNode } from 'react';
import { Button } from '@/components/ui/button';

export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <main className="mx-auto max-w-lg space-y-4 p-6" role="alert">
        <h1 className="title text-4xl">Something broke</h1>
        <p>Games on this device are saved after every move, so you can reload and carry on.</p>
        <p className="text-sm text-muted-foreground">{this.state.error.message}</p>
        <Button onClick={() => window.location.reload()}>Reload</Button>
      </main>
    );
  }
}
