import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { useTools } from '../store';
import CronTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const type = (text: string) => fireEvent.change(screen.getByLabelText('Cron expression'), { target: { value: text } });

describe('the Cron Parser tool', () => {
  it('says the schedule in words, field by field, with its next runs', async () => {
    render(<CronTool />);
    type('0 9 * * 1-5');
    expect(await screen.findByText(/Monday through Friday/, { selector: 'p' })).toBeInTheDocument();
    const fields = within(screen.getByRole('region', { name: 'Field by field' }));
    expect(fields.getByRole('rowheader', { name: 'Hour' }).closest('tr')).toHaveTextContent('hour 9');
    expect(fields.getByRole('rowheader', { name: 'Day of week' }).closest('tr')).toHaveTextContent('Monday through Friday');
    const runs = within(screen.getByRole('region', { name: 'Next runs' }));
    // A header row and the 10 runs.
    expect(runs.getAllByRole('row')).toHaveLength(11);
    expect(screen.getByText(/^Five fields/)).toBeInTheDocument();
  });

  it('lists as many runs as asked, and reads macros and seconds', async () => {
    render(<CronTool />);
    fireEvent.change(screen.getByLabelText('Runs to list'), { target: { value: '3' } });
    type('@hourly');
    expect(await screen.findByText('@hourly is short for 0 * * * *.')).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'Next runs' })).getAllByRole('row')).toHaveLength(4);
    type('*/10 * * * * *');
    expect(await screen.findByText(/^Six fields, read with seconds first/)).toBeInTheDocument();
  });

  it('names the field at fault and how to fix it', async () => {
    render(<CronTool />);
    type('0 25 * * *');
    expect(await screen.findByRole('alert')).toHaveTextContent('Hour 25 is out of range: it goes from 0 to 23.');
    expect(screen.getByLabelText('Cron expression')).toHaveAttribute('aria-invalid', 'true');
    expect(screen.queryByRole('region', { name: 'Next runs' })).toBeNull();
  });

  it('says when a schedule never runs', async () => {
    render(<CronTool />);
    type('0 0 30 2 *');
    expect(await screen.findByRole('alert')).toHaveTextContent(/This schedule never runs/);
  });
});
