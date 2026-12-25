import * as common from '../src/common';

describe('formatMoney', () => {
  it('groups thousands', () => {
    expect(common.formatMoney(12000)).toBe('RWF 12,000');
  });
});
