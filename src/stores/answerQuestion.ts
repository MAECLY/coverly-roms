import type { DeviceQuestion } from '@/ipc/types';

import { useDevicesStore } from './devicesStore';

/** Tells the backend. «Es otra tarjeta» is said of every device it may
 * have been. */
export async function answerQuestion(
  question: DeviceQuestion,
  deviceId: string | null,
): Promise<void> {
  const { answer } = useDevicesStore.getState();
  if (deviceId !== null) {
    await answer(deviceId, 'it-is');
    return;
  }
  for (const o of question.options) {
    // The answer about one may settle the others.
    const now = useDevicesStore
      .getState()
      .view?.devices.find((d) => d.id === o.device_id);
    if (now?.question && !(await answer(o.device_id, 'it-is-another'))) return;
  }
}
