import { Injectable, NotFoundException } from '@nestjs/common';
import { CreateUserDto } from '../dto/createUser';
import { User } from '../entities/user';

@Injectable()
export class UsersService {
  private readonly users: User[] = [];

  create(dto: CreateUserDto): User {
    const user = { id: this.users.length + 1, ...dto };
    this.users.push(user);
    return user;
  }

  findOne(id: number): User {
    const user = this.users.find((candidate) => candidate.id === id);
    if (!user) throw new NotFoundException(`User ${id} not found`);
    return user;
  }

  emailOf(id: number): string {
    return this.findOne(id).email;
  }
}
