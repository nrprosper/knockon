import { UsersService } from '../src/modules/users/services/users';

describe('UsersService', () => {
  it('finds a created user', () => {
    const users = new UsersService();
    const { id } = users.create({ email: 'b@example.com', role: 'admin' });

    expect(users.findOne(id).email).toBe('b@example.com');
    expect(users['findOne'](id).role).toBe('admin');
  });
});
